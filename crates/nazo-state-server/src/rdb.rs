//! Redis length, LZF and checksum primitives shared by snapshot and FUNCTION payloads.
use crate::resp;
mod array;
#[cfg(feature = "probabilistic")]
mod bloom;
#[cfg(feature = "probabilistic")]
mod countmin;
#[cfg(feature = "probabilistic")]
mod cuckoo;
#[cfg(feature = "probabilistic")]
mod digest;
#[cfg(feature = "json")]
mod json;
#[cfg(test)]
mod json_capability_tests;
#[cfg(feature = "search")]
pub(super) mod search;
mod stream;
mod subkeys;
#[cfg(feature = "search")]
mod suggestion;
#[cfg(feature = "timeseries")]
mod timeseries;
#[cfg(feature = "probabilistic")]
mod topk;
#[cfg(feature = "vector")]
mod vector;
pub(crate) fn crc64(bytes: &[u8]) -> u64 {
    static TABLE: [[u64; 256]; 8] = {
        let mut table = [[0_u64; 256]; 8];
        let mut index = 0;
        while index < 256 {
            let mut crc = index as u64;
            let mut bit = 0;
            while bit < 8 {
                crc = (crc >> 1)
                    ^ if crc & 1 == 0 {
                        0
                    } else {
                        0x95AC_9329_AC4B_C9B5
                    };
                bit += 1;
            }
            table[0][index] = crc;
            index += 1;
        }
        index = 0;
        while index < 256 {
            let mut crc = table[0][index];
            let mut slice = 1;
            while slice < 8 {
                crc = (crc >> 8) ^ table[0][(crc & 255) as usize];
                table[slice][index] = crc;
                slice += 1;
            }
            index += 1;
        }
        table
    };
    let mut crc = 0_u64;
    let (chunks, remainder) = bytes.as_chunks::<8>();
    for chunk in chunks {
        let word = crc ^ u64::from_le_bytes(*chunk);
        crc = TABLE[7][(word & 255) as usize]
            ^ TABLE[6][((word >> 8) & 255) as usize]
            ^ TABLE[5][((word >> 16) & 255) as usize]
            ^ TABLE[4][((word >> 24) & 255) as usize]
            ^ TABLE[3][((word >> 32) & 255) as usize]
            ^ TABLE[2][((word >> 40) & 255) as usize]
            ^ TABLE[1][((word >> 48) & 255) as usize]
            ^ TABLE[0][(word >> 56) as usize];
    }
    for &byte in remainder {
        crc = (crc >> 8) ^ TABLE[0][((crc ^ u64::from(byte)) & 255) as usize];
    }
    crc
}

#[cfg(test)]
mod checksum_tests {
    use super::crc64;

    #[test]
    fn redis_crc_matches_bitwise_definition_at_every_chunk_boundary() {
        fn scalar(bytes: &[u8]) -> u64 {
            let mut crc = 0;
            for &byte in bytes {
                crc ^= u64::from(byte);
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
        assert_eq!(crc64(b"123456789"), 0xe9c6_d914_c4b8_d9ca);
        let bytes: Vec<_> = (0..65_544).map(|i| ((i * 17) ^ (i >> 3)) as u8).collect();
        for offset in 0..8 {
            for size in (0..80).chain([127, 128, 255, 256, 4095, 4096, 65_536]) {
                let input = &bytes[offset..offset + size];
                assert_eq!(crc64(input), scalar(input), "offset={offset} size={size}");
            }
        }
    }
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
    // Each LZF match emits at most 264 bytes and consumes at least two
    // encoded bytes. Reject impossible lengths before reserving memory.
    if size > input.len().saturating_mul(132) {
        return Err("Invalid LZF output size".into());
    }
    let mut raw = Vec::new();
    raw.try_reserve_exact(size)
        .map_err(|error| error.to_string())?;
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
use nazo_state::{Change, DatabaseId};
use std::{
    collections::{BTreeMap, BTreeSet},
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
fn decode(
    bytes: &[u8],
    databases: crate::database::DatabaseLimit,
    stream_config: nazo_state::native::StreamConfig,
    array_config: nazo_state::native::ArrayConfig,
) -> Result<(Image, BTreeSet<Vec<u8>>, u64), String> {
    let (image, protected, database, consumed) =
        decode_prefix(bytes, databases, stream_config, array_config)?;
    if consumed != bytes.len() {
        return Err("trailing bytes after Redis RDB".into());
    }
    Ok((image, protected, database))
}
type DecodedPrefix = (Image, BTreeSet<Vec<u8>>, u64, usize);

fn decode_prefix(
    bytes: &[u8],
    databases: crate::database::DatabaseLimit,
    stream_config: nazo_state::native::StreamConfig,
    array_config: nazo_state::native::ArrayConfig,
) -> Result<DecodedPrefix, String> {
    let mut body = bytes;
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
    let mut protected = BTreeSet::new();
    #[cfg(feature = "lua")]
    let mut functions = crate::script::library::Snapshot::default();
    #[cfg(feature = "search")]
    let mut search = search::Snapshot::default();
    let mut templates = subkeys::Templates::new();
    let mut budget = bytes.len().saturating_mul(132);
    let mut effective_db = 0;
    let mut stream_db = 0;
    let mut expires_at = None;
    let mut no_evict = false;
    loop {
        match take(&mut body, 1)?[0] {
            241 => no_evict = true,
            245 => {
                #[cfg(feature = "lua")]
                functions.load(&string(&mut body, &mut budget)?)?;
                #[cfg(not(feature = "lua"))]
                return Err("Lua function RDB decoding requires the lua capability".into());
            }
            #[cfg(feature = "search")]
            247 => {
                let identity = length(&mut body)? as u64;
                search.load(identity, &mut body, &mut budget)?;
            }
            #[cfg(not(feature = "search"))]
            247 => return Err("Search capability required for RDB module auxiliary data".into()),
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
            242 => subkeys::template(&mut body, &mut budget, &mut templates)?,
            244 => {
                let slot = length(&mut body)?;
                if slot >= 16384 {
                    return Err("invalid RDB slot id".into());
                }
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
            op @ (0 | 1 | 2 | 4 | 5 | 7 | 11 | 15 | 16 | 17 | 18 | 19 | 20 | 21 | 22 | 23 | 24
            | 25 | 26 | 27 | 28 | 29 | 30 | 31 | 32 | 33 | 34 | 35) => {
                let key = string(&mut body, &mut budget)?;
                let value = value(
                    op,
                    &mut body,
                    &mut budget,
                    Some(&templates),
                    version,
                    stream_config,
                    array_config,
                )?;
                let at = expires_at.take();
                // An incoming full snapshot is a physical predecessor for
                // subsequent master effects. It may expire while in transit;
                // only the primary's later deletion may discard that value.
                let physical = DatabaseId(effective_db).with_key(&key, |k| k.to_vec());
                if std::mem::take(&mut no_evict) {
                    protected.insert(physical.clone());
                }
                if entries
                    .insert(
                        physical,
                        Change::Put {
                            value,
                            expires_at: at,
                        },
                    )
                    .is_some()
                {
                    return Err("duplicate RDB key".into());
                }
            }
            255 => {
                let end = bytes.len() - body.len();
                let expected = u64::from_le_bytes(take(&mut body, 8)?.try_into().unwrap());
                if expected != 0 && crc64(&bytes[..end]) != expected {
                    return Err("invalid Redis RDB checksum".into());
                }
                #[cfg(feature = "lua")]
                if let Some(value) = functions.finish()? {
                    entries.insert(crate::function_catalog::KEY.to_vec(), Change::set(value));
                }
                #[cfg(feature = "search")]
                search.finish(&mut entries)?;
                return Ok((entries, protected, stream_db, bytes.len() - body.len()));
            }
            op => return Err(format!("unsupported Redis RDB object or opcode {op}")),
        }
    }
}
pub(crate) fn install(
    db: &impl crate::engine::Engine,
    raw: &[u8],
    databases: crate::database::DatabaseLimit,
    published: impl FnOnce(),
) -> io::Result<u64> {
    let (image, protected, stream_db) =
        decode(raw, databases, db.stream_config(), db.array_config()).map_err(io::Error::other)?;
    replace_image(db, image, protected, published)?;
    Ok(stream_db)
}
fn replace_image(
    db: &impl crate::engine::Engine,
    image: Image,
    protected: BTreeSet<Vec<u8>>,
    published: impl FnOnce(),
) -> io::Result<()> {
    let entries = image
        .into_iter()
        .filter_map(|(key, change)| {
            if let Change::Put { value, expires_at } = change {
                Some(nazo_state::SnapshotEntry {
                    no_evict: protected.contains(&key),
                    key,
                    value,
                    expires_at,
                })
            } else {
                None
            }
        })
        .collect();
    db.replace_snapshot_with_publish(entries, published)
}

pub(crate) fn len(out: &mut Vec<u8>, n: u64) {
    if n < 64 {
        out.push(n as u8);
    } else if n < 16384 {
        out.extend_from_slice(&((n as u16) | 0x4000).to_be_bytes());
    } else if n <= u64::from(u32::MAX) {
        out.push(0x80);
        out.extend_from_slice(&(n as u32).to_be_bytes());
    } else {
        out.push(0x81);
        out.extend_from_slice(&n.to_be_bytes());
    }
}
pub(crate) fn string_out(out: &mut Vec<u8>, s: &[u8]) {
    len(out, s.len() as u64);
    out.extend_from_slice(s);
}
pub(crate) fn dump(object: &[u8]) -> Vec<u8> {
    let mut v = object.to_vec();
    v.extend_from_slice(&17_u16.to_le_bytes());
    v.extend_from_slice(&crc64(&v).to_le_bytes());
    v
}

#[cfg(test)]
pub(crate) fn object(value: &[u8]) -> io::Result<Vec<u8>> {
    object_at(value, b"", false)
}
pub(crate) fn object_at(
    value: &[u8],
    _logical_key: &[u8],
    _full_snapshot: bool,
) -> io::Result<Vec<u8>> {
    use nazo_state::EntryRef;
    use nazo_state::native::{Native, NativeBackend};
    struct Row<'a>(&'a [u8]);
    impl NativeBackend for Row<'_> {
        fn native_read_many<R>(
            &self,
            _: &[&[u8]],
            _: impl FnOnce(&[Option<&[u8]>]) -> R,
        ) -> io::Result<R> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn native_put_many(&self, _: &[(&[u8], &[u8])]) -> io::Result<()> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn native_ttl(&self, _: &[u8]) -> io::Result<Option<Option<Duration>>> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn native_expire(&self, _: &[u8], _: Option<Instant>) -> io::Result<bool> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn native_read<R>(&self, _: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
            Ok(f(Some(self.0)))
        }
        fn native_update<R>(
            &self,
            _: &[u8],
            _: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
        ) -> io::Result<R> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
    let native = Native::new(Row(value));
    let mut out = Vec::new();
    match nazo_state::native::value_type(value)? {
        "string" => {
            out.push(0);
            string_out(&mut out, nazo_state::native::decode_string(value)?);
        }
        "list" => {
            out.push(1);
            len(&mut out, native.llen(b"")? as u64);
            native.visit_lrange(b"", 0, -1, |v| {
                string_out(&mut out, v);
                Ok(())
            })?;
        }
        "stream" => stream::encode(value, &mut out)?,
        "array" => array::save(value, &mut out)?,
        "bitmap" => {
            let bitmap = nazo_state::native::BitmapView::new(value)?;
            out.push(33);
            len(&mut out, bitmap.byte_len());
            string_out(&mut out, bitmap.portable());
        }
        #[cfg(feature = "probabilistic")]
        "MBbloom--" => bloom::save(value, &mut out)?,
        #[cfg(feature = "probabilistic")]
        "MBbloomCF" => cuckoo::save(value, &mut out)?,
        #[cfg(feature = "probabilistic")]
        "TopK-TYPE" => topk::save(value, &mut out)?,
        #[cfg(feature = "probabilistic")]
        "CMSk-TYPE" => countmin::save(value, &mut out)?,
        #[cfg(feature = "probabilistic")]
        "TDIS-TYPE" => digest::save(value, &mut out)?,
        #[cfg(feature = "timeseries")]
        "TSDB-TYPE" => timeseries::save(value, _logical_key, _full_snapshot, &mut out)?,
        #[cfg(feature = "json")]
        "ReJSON-RL" => json::save(value, &mut out)?,
        #[cfg(feature = "search")]
        "trietype0" => suggestion::save(value, native.suggestion_len(b"")?, &mut out)?,
        #[cfg(feature = "vector")]
        "vectorset" => vector::save(value, &mut out)?,
        "set" => subkeys::set(value, native.scard(b"")?, &mut out)?,
        "hash" => subkeys::hash(value, native.hlen(b"")?, &mut out)?,
        "zset" => {
            out.push(5);
            len(&mut out, native.zcard(b"")? as u64);
            native.visit_zrange(b"", 0, -1, |member, score| {
                string_out(&mut out, member);
                out.extend_from_slice(&score.to_le_bytes());
                Ok(())
            })?;
        }
        kind => {
            return Err(io::Error::other(format!(
                "RDB encoding of {kind} is unavailable"
            )));
        }
    }
    Ok(out)
}
struct DecodedListpack {
    entries: Vec<(Vec<u8>, bool)>,
    canonical_bytes: usize,
}

fn listpack(pack: &[u8], version: u16) -> Result<Vec<Vec<u8>>, String> {
    Ok(listpack_typed(pack, version)?
        .entries
        .into_iter()
        .map(|(value, _)| value)
        .collect())
}
fn listpack_typed(mut pack: &[u8], version: u16) -> Result<DecodedListpack, String> {
    let size = pack.len();
    let mut canonical_bytes = size;
    if u32::from_le_bytes(take(&mut pack, 4)?.try_into().unwrap()) as usize != size {
        return Err("invalid listpack length".into());
    }
    let declared = u16::from_le_bytes(take(&mut pack, 2)?.try_into().unwrap());
    let mut values = Vec::new();
    while pack.first() != Some(&255) {
        let before = pack.len();
        let tag = take(&mut pack, 1)?[0];
        let val = match tag {
            0..=127 => tag.to_string().into_bytes(),
            128..=191 => take(&mut pack, usize::from(tag & 63))?.to_vec(),
            192..=223 => {
                let i = (i16::from(tag & 31) << 8) | i16::from(take(&mut pack, 1)?[0]);
                if i & 4096 != 0 { i - 8192 } else { i }
                    .to_string()
                    .into_bytes()
            }
            224..=239 => {
                let n = (usize::from(tag & 15) << 8) | usize::from(take(&mut pack, 1)?[0]);
                take(&mut pack, n)?.to_vec()
            }
            240 => {
                let n = u32::from_le_bytes(take(&mut pack, 4)?.try_into().unwrap()) as usize;
                take(&mut pack, n)?.to_vec()
            }
            241 => i16::from_le_bytes(take(&mut pack, 2)?.try_into().unwrap())
                .to_string()
                .into_bytes(),
            242 => {
                let b = take(&mut pack, 3)?;
                let v =
                    (i32::from(b[0]) | (i32::from(b[1]) << 8) | (i32::from(b[2]) << 16)) << 8 >> 8;
                v.to_string().into_bytes()
            }
            243 => i32::from_le_bytes(take(&mut pack, 4)?.try_into().unwrap())
                .to_string()
                .into_bytes(),
            244 => i64::from_le_bytes(take(&mut pack, 8)?.try_into().unwrap())
                .to_string()
                .into_bytes(),
            _ => return Err("unsupported listpack entry".into()),
        };
        let consumed = before - pack.len();
        let mut n = match consumed {
            0..=127 => 1,
            128..=16382 => 2,
            16383..=2097150 => 3,
            2097151..=268435454 => 4,
            _ => 5,
        };
        // RDB 14 and 15 may contain the compact boundary encoding emitted
        // by Redis 8.8–8.10. Account for its canonical width in Stream nodes.
        if matches!(version, 14 | 15)
            && matches!(consumed, 16383 | 2097151 | 268435455)
            && pack.get(..n - 1) == Some(&[0x7f, 0xff, 0xff, 0xff][..n - 1])
        {
            n -= 1;
            canonical_bytes += 1;
        }
        let back = take(&mut pack, n)?;
        if back[0] & 128 != 0 || back[1..].iter().any(|byte| byte & 128 == 0) {
            return Err("invalid listpack back length".into());
        }
        let decoded = back
            .iter()
            .try_fold(0_usize, |n, b| {
                n.checked_mul(128)?.checked_add(usize::from(b & 127))
            })
            .ok_or("invalid listpack back length")?;
        if decoded != consumed {
            return Err("invalid listpack back length".into());
        }
        values.push((val, matches!(tag, 0..=127 | 192..=223 | 241..=244)));
    }
    if take(&mut pack, 1)? != [255]
        || !pack.is_empty()
        || (declared != u16::MAX && usize::from(declared) != values.len())
    {
        return Err("invalid listpack element count".into());
    }
    Ok(DecodedListpack {
        entries: values,
        canonical_bytes,
    })
}
fn value(
    op: u8,
    s: &mut &[u8],
    budget: &mut usize,
    templates: Option<&subkeys::Templates>,
    version: u16,
    stream_config: nazo_state::native::StreamConfig,
    array_config: nazo_state::native::ArrayConfig,
) -> Result<Vec<u8>, String> {
    if op == 7 {
        let _id = length(s)? as u64;
        #[cfg(feature = "search")]
        if suggestion::matches(_id) {
            return suggestion::load(_id, s, budget);
        }
        #[cfg(feature = "probabilistic")]
        if countmin::matches(_id) {
            return countmin::load(_id, s, budget);
        }
        #[cfg(feature = "probabilistic")]
        if bloom::matches(_id) {
            return bloom::load(_id, s, budget);
        }
        #[cfg(feature = "probabilistic")]
        if cuckoo::matches(_id) {
            return cuckoo::load(_id, s, budget);
        }
        #[cfg(feature = "probabilistic")]
        if topk::matches(_id) {
            return topk::load(_id, s, budget);
        }
        #[cfg(feature = "probabilistic")]
        if digest::matches(_id) {
            return digest::load(_id, s, budget);
        }
        #[cfg(feature = "timeseries")]
        if timeseries::matches(_id) {
            return timeseries::load(_id, s, budget);
        }
        #[cfg(feature = "json")]
        if json::matches(_id) {
            return json::load(_id, s, budget);
        }
        #[cfg(feature = "vector")]
        if vector::matches(_id) {
            return vector::load(_id, s, budget);
        }
        return Err("Unsupported Redis module data type".into());
    }
    if op == 33 {
        let length = length(s)? as u64;
        let portable = string(s, budget)?;
        return nazo_state::native::bitmap_from_portable(length, &portable)
            .map_err(|e| e.to_string());
    }
    if op == 28 {
        return array::load(s, budget, array_config);
    }
    if matches!(op, 15 | 19 | 21 | 26 | 27) {
        return stream::decode(op, s, budget, version, stream_config);
    }
    if matches!(op, 22 | 23 | 24 | 25 | 29 | 30 | 31 | 32 | 34 | 35) {
        return subkeys::decode(op, s, budget, templates, version);
    }
    if op == 0 {
        return string(s, budget).map(nazo_state::native::encode_owned_string);
    }
    let mut pairs = Vec::new();
    let mut values = Vec::new();
    match op {
        1 | 2 | 4 | 5 => {
            let n = length(s)?;
            for _ in 0..n {
                let k = string(s, budget)?;
                if op == 4 {
                    pairs.push((k, string(s, budget)?));
                } else if op == 5 {
                    let score = f64::from_le_bytes(take(s, 8)?.try_into().unwrap());
                    if score.is_nan() {
                        return Err("invalid RDB score".into());
                    }
                    pairs.push((k, score.to_string().into_bytes()));
                } else {
                    values.push(k);
                }
            }
        }
        11 => {
            let encoded = string(s, budget)?;
            let mut b = &encoded[..];
            let width = u32::from_le_bytes(take(&mut b, 4)?.try_into().unwrap());
            let n = u32::from_le_bytes(take(&mut b, 4)?.try_into().unwrap()) as usize;
            if ![2, 4, 8].contains(&width)
                || n != b.len() / width as usize
                || !b.len().is_multiple_of(width as usize)
            {
                return Err("invalid intset".into());
            }
            for _ in 0..n {
                let v = match width {
                    2 => i64::from(i16::from_le_bytes(take(&mut b, 2)?.try_into().unwrap())),
                    4 => i64::from(i32::from_le_bytes(take(&mut b, 4)?.try_into().unwrap())),
                    _ => i64::from_le_bytes(take(&mut b, 8)?.try_into().unwrap()),
                };
                values.push(v.to_string().into_bytes());
            }
        }
        16 | 17 | 20 => {
            let bytes = string(s, budget)?;
            let mut items = listpack(&bytes, version)?.into_iter();
            if op == 20 {
                values.extend(items);
            } else {
                while let Some(k) = items.next() {
                    pairs.push((k, items.next().ok_or("odd listpack pairs")?));
                }
            }
        }
        18 => {
            let n = length(s)?;
            for _ in 0..n {
                let container = length(s)?;
                let bytes = string(s, budget)?;
                match container {
                    1 => values.push(bytes),
                    2 => values.extend(listpack(&bytes, version)?),
                    _ => return Err("invalid quicklist container".into()),
                }
            }
        }
        _ => return Err(format!("unsupported Redis RDB type {op}")),
    }
    if matches!(op, 4 | 16) {
        return subkeys::materialize(nazo_state::native::encode_hash_expirations(
            pairs
                .iter()
                .map(|(field, value)| (field.as_slice(), value.as_slice(), None)),
        ));
    }
    if matches!(op, 2 | 11 | 20) {
        let mut members = BTreeMap::new();
        for member in &values {
            if members.insert(member.as_slice(), 0).is_some() {
                return Err("duplicate RDB set member".into());
            }
        }
        return subkeys::materialize(nazo_state::native::encode_set_expirations(&members));
    }
    let store = nazo_state::ByteStore::new(1);
    let native = nazo_state::native::Native::new(&store);
    let apply = match op {
        1 | 18 => native.rpush(b"r", &values.iter().map(Vec::as_slice).collect::<Vec<_>>()),
        5 | 17 => {
            let members = pairs
                .iter()
                .map(|(k, v)| {
                    let n = std::str::from_utf8(v)
                        .ok()
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| !v.is_nan())
                        .ok_or("invalid zset score")?;
                    Ok((n, k.as_slice()))
                })
                .collect::<Result<Vec<_>, String>>()?;
            native.zadd_multiple(b"r", &members)
        }
        _ => unreachable!(),
    };
    apply.map_err(|e| e.to_string())?;
    store.get_owned(b"r").ok_or("empty RDB collection".into())
}
fn verified_dump(raw: &[u8]) -> io::Result<(&[u8], u16)> {
    let (object, tail) = raw
        .split_last_chunk::<10>()
        .ok_or_else(|| io::Error::other("DUMP payload version or checksum are wrong"))?;
    let version = u16::from_le_bytes(tail[..2].try_into().unwrap());
    let checksum = u64::from_le_bytes(tail[2..].try_into().unwrap());
    if version > 17 || checksum != 0 && crc64(&raw[..raw.len() - 8]) != checksum {
        return Err(io::Error::other(
            "DUMP payload version or checksum are wrong",
        ));
    }
    Ok((object, version))
}

#[cfg(feature = "timeseries")]
pub(crate) fn timeseries_dump(raw: &[u8]) -> io::Result<Vec<u8>> {
    let (object, version) = verified_dump(raw)?;
    let value = restored_object(object, version, Default::default(), Default::default())?;
    if !value.starts_with(&[0xff, nazo_state::native::timeseries::TAG]) {
        return Err(io::Error::other("shard returned a non-time-series value"));
    }
    Ok(value)
}

fn restored_object(
    object: &[u8],
    version: u16,
    stream_config: nazo_state::native::StreamConfig,
    array_config: nazo_state::native::ArrayConfig,
) -> io::Result<Vec<u8>> {
    let mut s = object;
    let tag = take(&mut s, 1).map_err(|_| io::Error::other("Bad data format"))?[0];
    let mut budget = object.len().saturating_add(10).saturating_mul(132);
    let result = value(
        tag,
        &mut s,
        &mut budget,
        None,
        version,
        stream_config,
        array_config,
    )
    .map_err(|_| io::Error::other("Bad data format"))?;
    if !s.is_empty() {
        return Err(io::Error::other("Bad data format"));
    }
    Ok(result)
}

pub(crate) fn command(
    db: &impl crate::engine::Engine,
    a: crate::resp::Args<'_>,
    out: &mut Vec<u8>,
) -> io::Result<bool> {
    if a.at(0).eq_ignore_ascii_case(b"DUMP") {
        if a.len() != 2 {
            resp::wrong_arity(out, b"dump");
            return Ok(true);
        }
        nazo_state::native::Native::new(crate::commands::Adapter(db)).snapshot_read(
            a.at(1),
            |v| {
                match v {
                    None => {
                        resp::bulk(out, None);
                    }
                    Some(v) => match object_at(v, a.at(1), false) {
                        Ok(raw) => {
                            resp::bulk(out, Some(&dump(&raw)));
                        }
                        Err(e) => {
                            out.extend_from_slice(b"-ERR ");
                            resp::error(out, &e.to_string());
                        }
                    },
                }
                Ok(())
            },
        )?;
        return Ok(true);
    }
    if !a.at(0).eq_ignore_ascii_case(b"RESTORE") && !a.at(0).eq_ignore_ascii_case(b"RESTORE-ASKING")
    {
        return Ok(false);
    }
    if a.len() < 4 {
        resp::wrong_arity(out, a.at(0));
        return Ok(true);
    }
    use nazo_state::{Codec, DecimalI64};
    let mut replace = false;
    let mut absolute = false;
    let mut idle = false;
    let mut frequency = false;
    let mut words = a.tail(4);
    while let Some(word) = words.next() {
        if word.eq_ignore_ascii_case(b"REPLACE") {
            replace = true;
        } else if word.eq_ignore_ascii_case(b"ABSTTL") {
            absolute = true;
        } else if word.eq_ignore_ascii_case(b"IDLETIME") && !frequency
            || word.eq_ignore_ascii_case(b"FREQ") && !idle
        {
            let Some(arg) = words.next() else {
                resp::error(out, "-ERR syntax error");
                return Ok(true);
            };
            let Ok(number) = DecimalI64::decode(arg) else {
                resp::error(out, "-ERR value is not an integer or out of range");
                return Ok(true);
            };
            if word.eq_ignore_ascii_case(b"IDLETIME") {
                if number < 0 {
                    resp::error(out, "-ERR Invalid IDLETIME value, must be >= 0");
                    return Ok(true);
                }
                idle = true;
            } else {
                if !(0..=255).contains(&number) {
                    resp::error(out, "-ERR Invalid FREQ value, must be >= 0 and <= 255");
                    return Ok(true);
                }
                frequency = true;
            }
        } else {
            resp::error(out, "-ERR syntax error");
            return Ok(true);
        }
    }
    let mut failure = None;
    let now = db.command_time();
    db.indexed_commit(&[a.at(1)], |rows| {
        let (change, ()) = (|old: Option<nazo_state::EntryRef<'_, [u8]>>| {
            if old.is_some() && !replace {
                resp::error(out, "-BUSYKEY Target key name already exists.");
                return (Change::Keep, ());
            }
            let Ok(ttl) = DecimalI64::decode(a.at(2)) else {
                resp::error(out, "-ERR value is not an integer or out of range");
                return (Change::Keep, ());
            };
            if ttl < 0 {
                resp::error(out, "-ERR Invalid TTL value, must be >= 0");
                return (Change::Keep, ());
            }
            let (object, version) = match verified_dump(a.at(3)) {
                Ok(payload) => payload,
                Err(e) => {
                    out.extend_from_slice(b"-ERR ");
                    resp::error(out, &e.to_string());
                    return (Change::Keep, ());
                }
            };
            if ttl != 0 && !absolute {
                let now_ms = crate::engine::clock()
                    .sample_at(now)
                    .and_then(|(wall, _)| wall.duration_since(UNIX_EPOCH).ok())
                    .and_then(|duration| i64::try_from(duration.as_millis()).ok());
                if now_ms.is_none_or(|now| now.checked_add(ttl).is_none()) {
                    resp::error(
                        out,
                        &format!(
                            "-ERR invalid expire time in '{}' command",
                            String::from_utf8_lossy(a.at(0)).to_ascii_lowercase(),
                        ),
                    );
                    return (Change::Keep, ());
                }
            }
            let value =
                match restored_object(object, version, db.stream_config(), db.array_config()) {
                    Ok(value) => value,
                    Err(error) => {
                        out.extend_from_slice(b"-ERR ");
                        resp::error(out, &error.to_string());
                        return (Change::Keep, ());
                    }
                };
            let at = if ttl == 0 {
                None
            } else {
                let n = Duration::from_millis(ttl as u64);
                let at = if absolute {
                    UNIX_EPOCH
                        .checked_add(n)
                        .and_then(|t| crate::engine::clock().to_instant(t))
                } else {
                    now.checked_add(n)
                };
                if at.is_none() {
                    failure = Some(io::Error::other("restore deadline out of range"));
                    return (Change::Keep, ());
                }
                at
            };
            out.extend_from_slice(resp::OK);
            let change = if !crate::replay::replaying() && at.is_some_and(|t| t <= now) {
                if old.is_some() {
                    Change::Delete
                } else {
                    Change::Keep
                }
            } else {
                Change::Put {
                    value,
                    expires_at: at,
                }
            };
            (change, ())
        })(rows[0]);
        let edit = match change {
            Change::Put { value, expires_at } => nazo_state::TransactionEdit::Put {
                value,
                expires_at,
                no_evict: rows[0].is_some_and(|row| row.no_evict),
                access: Default::default(),
            },
            change => change.into(),
        };
        Ok((vec![edit], ()))
    })?;
    if let Some(e) = failure {
        return Err(e);
    }
    Ok(true)
}

#[cfg(all(test, feature = "replication"))]
mod expired_snapshot_tests {
    use super::*;

    #[test]
    fn incoming_snapshot_keeps_expired_predecessors_until_authoritative_delete() {
        let store = nazo_state::ByteStore::new(4);
        crate::engine::Engine::set_replica_mode(&store, true);
        let mut raw = b"REDIS0017".to_vec();
        raw.push(252);
        let expired_ms = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
            - 1000;
        raw.extend_from_slice(&expired_ms.to_le_bytes());
        raw.push(0);
        string_out(&mut raw, b"delayed");
        string_out(&mut raw, b"7");
        raw.push(255);
        raw.extend_from_slice(&crc64(&raw).to_le_bytes());
        install(&store, &raw, Default::default(), || {}).unwrap();
        let key = DatabaseId(0).with_key(b"delayed", <[u8]>::to_vec);
        store
            .transaction_replay_scope_with_publish(
                |read| {
                    let entry = read.entry(&key).unwrap();
                    assert_eq!(entry.value, b"7");
                    assert!(entry.expires_at.is_some_and(|at| at < read.command_time()));
                    assert!(!read.expired(&key));
                    Ok((vec![], ()))
                },
                || {},
            )
            .unwrap();
        store
            .transaction_scope(|read| {
                assert!(read.entry(&key).is_none());
                Ok((vec![], ()))
            })
            .unwrap();
    }
}

#[cfg(test)]
mod function_snapshot_tests {
    use super::*;
    use crate::{EmbeddedCommands, resp_codec::RespVersion};
    #[cfg(feature = "lua")]
    use std::cell::Cell;

    fn image(sources: &[&[u8]], malformed_tail: bool) -> Vec<u8> {
        let mut raw = b"REDIS0017".to_vec();
        for source in sources {
            raw.push(245);
            string_out(&mut raw, source);
        }
        // A binary logical key cannot alias the service's function catalog.
        raw.push(0);
        string_out(&mut raw, b"\xffFN");
        string_out(&mut raw, b"user value");
        raw.push(if malformed_tail { 241 } else { 255 });
        raw.extend_from_slice(&crc64(&raw).to_le_bytes());
        raw
    }

    #[cfg(feature = "lua")]
    #[test]
    fn function_snapshot_validation_never_partially_replaces_the_live_catalog() {
        let store = nazo_state::ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(RespVersion::Resp2);
        let old = b"#!lua name=old\nlocal n=0;redis.register_function('old',function() n=n+1;return n end)";
        let incoming =
            b"#!lua name=incoming\nredis.register_function('incoming',function() return 42 end)";
        assert!(
            client
                .command(&[b"FUNCTION", b"LOAD", old])
                .unwrap()
                .starts_with(b"$")
        );
        assert_eq!(
            client.command(&[b"SET", b"old-key", b"unchanged"]).unwrap(),
            resp::OK
        );
        let saved = client.command(&[b"FUNCTION", b"DUMP"]).unwrap();
        let failures = [
            image(&[incoming, incoming], false),
            image(&[incoming, b"#!lua name=bad\nthis is not a program"], false),
            image(&[incoming], true),
        ];
        for (index, raw) in failures.iter().enumerate() {
            assert!(
                install(&store, raw, Default::default(), || panic!(
                    "failed import published"
                ))
                .is_err()
            );
            assert_eq!(client.command(&[b"FUNCTION", b"DUMP"]).unwrap(), saved);
            assert_eq!(
                client.command(&[b"GET", b"old-key"]).unwrap(),
                b"$9\r\nunchanged\r\n"
            );
            assert_eq!(
                client.command(&[b"FCALL", b"old", b"0"]).unwrap(),
                format!(":{}\r\n", index + 1).as_bytes()
            );
        }
        let called = Cell::new(0);
        install(
            &store,
            &image(&[incoming], false),
            Default::default(),
            || called.set(called.get() + 1),
        )
        .unwrap();
        assert_eq!(called.get(), 1);
        assert_eq!(client.command(&[b"GET", b"old-key"]).unwrap(), b"$-1\r\n");
        assert_eq!(
            client.command(&[b"GET", b"\xffFN"]).unwrap(),
            b"$10\r\nuser value\r\n"
        );
        assert_eq!(
            client.command(&[b"FCALL", b"incoming", b"0"]).unwrap(),
            b":42\r\n"
        );
        assert!(
            client
                .command(&[b"FCALL", b"old", b"0"])
                .unwrap()
                .starts_with(b"-")
        );
        install(&store, &image(&[], false), Default::default(), || {
            called.set(called.get() + 1)
        })
        .unwrap();
        assert_eq!(called.get(), 2);
        assert_eq!(client.command(&[b"FUNCTION", b"LIST"]).unwrap(), b"*0\r\n");
    }
    #[cfg(not(feature = "lua"))]
    #[test]
    fn unsupported_function_snapshot_keeps_live_native_rows() {
        let store = nazo_state::ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(RespVersion::Resp2);
        let opaque = b"opaque native function row";
        store.insert(crate::function_catalog::KEY, opaque);
        assert_eq!(
            client.command(&[b"SET", b"old-key", b"unchanged"]).unwrap(),
            resp::OK
        );
        let incoming =
            b"#!lua name=incoming\nredis.register_function('incoming',function() return 42 end)";
        let error = install(
            &store,
            &image(&[incoming], false),
            Default::default(),
            || panic!("unsupported import published"),
        )
        .unwrap_err();
        assert!(error.to_string().contains("lua capability"));
        assert_eq!(
            store.get_owned(crate::function_catalog::KEY).unwrap(),
            opaque
        );
        assert_eq!(
            client.command(&[b"GET", b"old-key"]).unwrap(),
            b"$9\r\nunchanged\r\n"
        );
        assert_eq!(client.command(&[b"GET", b"\xffFN"]).unwrap(), b"$-1\r\n");
    }
}

#[cfg(test)]
mod collection_codec_tests {
    use super::*;
    #[cfg(feature = "probabilistic")]
    use nazo_state::native::probabilistic::Sketch;
    use nazo_state::native::{ArrayConfig, ArrayView};

    // Actual Redis 8.12.0 DUMP payloads. The CMS body uses RDB LZF; the
    // array includes immediate integer/float/small-string entries, a binary
    // value, a sparse index beyond u32, and a distinct insertion cursor.
    const ARRAY: &str = "1c06014538000107000000000000000101f7ffffffffffffff0202000000000000f83f03030568656c6c6f04030200ff81000000010000000003036661721100ab1affa91a629901";
    const CMS: &str = "078108c4a4f9360f100102080203020e020405c31d4060010000800000078006e00007e01700000ee00620c03fe0030020130000001100b13ac17597355374";

    fn bytes(text: &str) -> Vec<u8> {
        text.as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    #[test]
    fn actual_array_payload_preserves_logical_state() {
        let config = ArrayConfig {
            slice_size: 256,
            ..Default::default()
        };
        let payload = bytes(ARRAY);
        let (encoded, version) = verified_dump(&payload).unwrap();
        let array = restored_object(encoded, version, Default::default(), config).unwrap();
        let view = ArrayView::open(Some(&array)).unwrap();
        assert_eq!(view.slice_size, 256);
        assert_eq!(view.cursor, Some(1336));
        assert_eq!(view.len, 4294967297);
        assert_eq!(
            view.entries().collect::<io::Result<Vec<_>>>().unwrap(),
            vec![
                (0, b"7".as_slice()),
                (1, b"-9"),
                (2, b"1.5"),
                (3, b"hello"),
                (4, b"\x00\xff"),
                (4294967296, b"far"),
            ]
        );
        assert_eq!(
            restored_object(&object(&array).unwrap(), 17, Default::default(), config).unwrap(),
            array
        );
    }

    #[test]
    fn actual_countmin_payload_follows_compiled_capability() {
        let payload = bytes(CMS);
        let (encoded, version) = verified_dump(&payload).unwrap();
        let config = ArrayConfig::default();
        #[cfg(not(feature = "probabilistic"))]
        assert!(restored_object(encoded, version, Default::default(), config).is_err());
        #[cfg(feature = "probabilistic")]
        {
            let cms = restored_object(encoded, version, Default::default(), config).unwrap();
            let Sketch::CountMin(sketch) = Sketch::open(&cms).unwrap() else {
                panic!("count-min type lost")
            };
            assert_eq!(
                (sketch.width, sketch.depth, sketch.cell_size, sketch.count),
                (8, 3, 4, 14)
            );
            assert_eq!(
                (
                    sketch.query(b"alpha"),
                    sketch.query(b"beta"),
                    sketch.query(b"absent")
                ),
                (7, 7, 0)
            );
            assert_eq!(
                restored_object(&object(&cms).unwrap(), 17, Default::default(), config).unwrap(),
                cms
            );
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct SnapshotOptions {
    pub(crate) exclude_data: bool,
    pub(crate) exclude_functions: bool,
    pub(crate) no_checksum: bool,
}

pub(crate) fn deadline(at: Option<std::time::Instant>) -> io::Result<Option<u64>> {
    at.map(|at| {
        crate::engine::clock()
            .sample_at(at)
            .and_then(|(wall, _)| wall.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|value| u64::try_from(value.as_millis()).ok())
            .ok_or_else(|| io::Error::other("invalid replication TTL"))
    })
    .transpose()
}

pub(crate) fn snapshot(read: &dyn nazo_state::TransactionRead) -> io::Result<Vec<u8>> {
    snapshot_with(read, SnapshotOptions::default())
}
pub(crate) fn snapshot_with(
    read: &dyn nazo_state::TransactionRead,
    options: SnapshotOptions,
) -> io::Result<Vec<u8>> {
    let mut out = b"REDIS0017".to_vec();
    if !options.exclude_functions
        && let Some(row) = read.entry(crate::function_catalog::KEY)
    {
        if row.expires_at.is_some() {
            return Err(io::Error::other("function catalog has an expiration"));
        }
        out.extend_from_slice(
            crate::function_catalog::rdb_body(row.value).map_err(io::Error::other)?,
        );
    }
    let catalog = if options.exclude_data {
        None
    } else {
        read.entry(nazo_state::native::catalog::SEARCH)
    };
    if let Some(row) = catalog {
        if row.expires_at.is_some() {
            return Err(io::Error::other("Search metadata has an expiration"));
        }
        #[cfg(feature = "search")]
        search::before(row.value, &mut out)?;
        #[cfg(not(feature = "search"))]
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Search capability required to encode the persisted index catalog as RDB",
        ));
    }
    let mut selected = None;
    if !options.exclude_data {
        read.visit(&mut |physical, row| {
            if physical == crate::function_catalog::KEY {
                return Ok(());
            }
            if nazo_state::native::catalog::search_metadata(physical) {
                #[cfg(feature = "search")]
                return Ok(());
                #[cfg(not(feature = "search"))]
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "Search capability required to encode persisted index metadata as RDB",
                ));
            }
            let (database, key) = crate::database::unpack(physical)?;
            if selected != Some(database) {
                out.push(254);
                len(&mut out, database);
                selected = Some(database);
            }
            if let Some(at) = deadline(row.expires_at)? {
                out.push(252);
                out.extend_from_slice(&at.to_le_bytes());
            }
            if row.no_evict {
                out.push(241);
            }
            if nazo_state::native::value_type(row.value)? == "string" {
                // Large strings already have their final RDB representation.
                // Avoid allocating and copying a second complete object body.
                out.push(0);
                string_out(&mut out, key);
                string_out(&mut out, nazo_state::native::decode_string(row.value)?);
            } else {
                let data = object_at(row.value, key, true)?;
                out.push(data[0]);
                string_out(&mut out, key);
                out.extend_from_slice(&data[1..]);
            }
            Ok(())
        })?;
    }
    #[cfg(feature = "search")]
    if let Some(row) = catalog {
        search::after(row.value, &mut out)?;
    }
    out.push(255);
    // Values are emitted without compression, also satisfying an explicit
    // rdb-no-compress request without an alternate snapshot encoder.
    let checksum = if options.no_checksum { 0 } else { crc64(&out) };
    out.extend_from_slice(&checksum.to_le_bytes());
    Ok(out)
}
