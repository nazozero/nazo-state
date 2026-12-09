//! Redis length, LZF and checksum primitives shared by snapshot and FUNCTION payloads.
use crate::resp;
mod subkeys;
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
use nazo_state::{Change, DatabaseId};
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
    let mut templates = subkeys::Templates::new();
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
            op @ (0 | 1 | 2 | 4 | 5 | 11 | 16 | 17 | 18 | 20 | 22 | 23 | 24 | 25 | 29 | 30 | 31
            | 32 | 34 | 35) => {
                let key = string(&mut body, &mut budget)?;
                let value = value(op, &mut body, &mut budget, Some(&templates))?;
                let at = expires_at.take();
                if at.is_none_or(|d| d > Instant::now()) {
                    let physical = DatabaseId(effective_db).with_key(&key, |k| k.to_vec());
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
    let (image, stream_db) = decode(raw, databases).map_err(io::Error::other)?;
    let entries = image
        .into_iter()
        .filter_map(|(key, change)| {
            if let Change::Put { value, expires_at } = change {
                Some(nazo_state::SnapshotEntry {
                    key,
                    value,
                    expires_at,
                })
            } else {
                None
            }
        })
        .collect();
    db.replace_snapshot(entries)?;
    Ok(stream_db)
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
pub(crate) fn object(value: &[u8]) -> io::Result<Vec<u8>> {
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
fn listpack(pack: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    Ok(listpack_typed(pack)?
        .into_iter()
        .map(|(value, _)| value)
        .collect())
}
fn listpack_typed(mut pack: &[u8]) -> Result<Vec<(Vec<u8>, bool)>, String> {
    let size = pack.len();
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
        let n = match consumed {
            0..=127 => 1,
            128..=16382 => 2,
            16383..=2097150 => 3,
            2097151..=268435454 => 4,
            _ => 5,
        };
        let back = take(&mut pack, n)?;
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
        if values.len() > resp::MAX_BULK / size_of::<Vec<u8>>() {
            return Err("listpack item limit".into());
        }
    }
    if take(&mut pack, 1)? != [255]
        || !pack.is_empty()
        || (declared != u16::MAX && usize::from(declared) != values.len())
    {
        return Err("invalid listpack element count".into());
    }
    Ok(values)
}
fn value(
    op: u8,
    s: &mut &[u8],
    budget: &mut usize,
    templates: Option<&subkeys::Templates>,
) -> Result<Vec<u8>, String> {
    if matches!(op, 22 | 23 | 24 | 25 | 29 | 30 | 31 | 32 | 34 | 35) {
        return subkeys::decode(op, s, budget, templates);
    }
    if op == 0 {
        return string(s, budget).map(nazo_state::native::encode_owned_string);
    }
    let mut pairs = Vec::new();
    let mut values = Vec::new();
    match op {
        1 | 2 | 4 | 5 => {
            let n = length(s)?;
            if n > *budget / 2 {
                return Err("RDB aggregate item limit".into());
            }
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
            let mut items = listpack(&bytes)?.into_iter();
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
            if n > *budget / 2 {
                return Err("RDB quicklist node limit".into());
            }
            for _ in 0..n {
                let container = length(s)?;
                let bytes = string(s, budget)?;
                match container {
                    1 => values.push(bytes),
                    2 => values.extend(listpack(&bytes)?),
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
pub(crate) fn restore(raw: &[u8]) -> io::Result<Vec<u8>> {
    let (object, tail) = raw
        .split_last_chunk::<10>()
        .ok_or_else(|| io::Error::other("DUMP payload version or checksum are wrong"))?;
    if u16::from_le_bytes(tail[..2].try_into().unwrap()) > 17
        || crc64(&raw[..raw.len() - 8]) != u64::from_le_bytes(tail[2..].try_into().unwrap())
    {
        return Err(io::Error::other(
            "DUMP payload version or checksum are wrong",
        ));
    }
    let mut s = object;
    let tag = take(&mut s, 1).map_err(|_| io::Error::other("Bad data format"))?[0];
    let mut budget = resp::MAX_BULK;
    let result =
        value(tag, &mut s, &mut budget, None).map_err(|_| io::Error::other("Bad data format"))?;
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
        db.get(a.at(1), |v| match v {
            None => {
                resp::bulk(out, None);
            }
            Some(v) => match object(v) {
                Ok(raw) => {
                    resp::bulk(out, Some(&dump(&raw)));
                }
                Err(e) => {
                    out.extend_from_slice(b"-ERR ");
                    resp::error(out, &e.to_string());
                }
            },
        })?;
        return Ok(true);
    }
    if !a.at(0).eq_ignore_ascii_case(b"RESTORE") {
        return Ok(false);
    }
    if a.len() < 4 {
        resp::wrong_arity(out, b"restore");
        return Ok(true);
    }
    use nazo_state::{Codec, DecimalI64};
    let Ok(ttl) = DecimalI64::decode(a.at(2)) else {
        resp::error(out, "-ERR value is not an integer or out of range");
        return Ok(true);
    };
    if ttl < 0 {
        resp::error(out, "-ERR Invalid TTL value, must be >= 0");
        return Ok(true);
    }
    let mut replace = false;
    let mut absolute = false;
    let mut words = a.tail(4);
    while let Some(word) = words.next() {
        if word.eq_ignore_ascii_case(b"REPLACE") {
            replace = true;
        } else if word.eq_ignore_ascii_case(b"ABSTTL") {
            absolute = true;
        } else if word.eq_ignore_ascii_case(b"IDLETIME") || word.eq_ignore_ascii_case(b"FREQ") {
            let Some(arg) = words.next() else {
                resp::error(out, "-ERR syntax error");
                return Ok(true);
            };
            if DecimalI64::decode(arg).is_err() {
                resp::error(out, "-ERR value is not an integer or out of range");
                return Ok(true);
            }
        } else {
            resp::error(out, "-ERR syntax error");
            return Ok(true);
        }
    }
    let mut failure = None;
    let now = db.command_time();
    db.update(a.at(1), |old| {
        if old.is_some() && !replace {
            resp::error(out, "-BUSYKEY Target key name already exists.");
            return (Change::Keep, ());
        }
        let value = match restore(a.at(3)) {
            Ok(v) => v,
            Err(e) => {
                out.extend_from_slice(b"-ERR ");
                resp::error(out, &e.to_string());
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
        let change = if at.is_some_and(|t| t <= now) {
            Change::Delete
        } else {
            Change::Put {
                value,
                expires_at: at,
            }
        };
        (change, ())
    })?;
    if let Some(e) = failure {
        return Err(e);
    }
    Ok(true)
}
