//! Function libraries use one service-private physical key. A logical key
//! starting with ff always has a nine-byte DB prefix, including in DB zero.
use super::{err_text, vm::Vm};
use crate::{
    engine::Engine,
    resp::{self, Args, bulk, error},
    resp_codec::RespVersion,
};
use nazo_state::Change;
use std::{collections::BTreeMap, io, sync::Arc};
pub(crate) const CATALOG: &[u8] = b"\xffFN";
pub(super) struct Library {
    name: Vec<u8>,
    source: Arc<[u8]>,
    entries: Vec<Function>,
    live: std::sync::Mutex<(Vm, Vec<mlua::Function>)>,
}
#[derive(Clone)]
struct Function {
    name: Vec<u8>,
    description: Option<String>,
    flags: Vec<String>,
}
impl Library {
    pub(super) fn select(&self, name: &[u8]) -> Option<(usize, bool)> {
        self.entries
            .iter()
            .enumerate()
            .find(|(_, f)| f.name.eq_ignore_ascii_case(name))
            .map(|(index, f)| (index, f.flags.iter().any(|v| v == "no-writes")))
    }
    pub(super) fn with_function<R>(
        &self,
        index: usize,
        run: impl FnOnce(&Vm, &mlua::Function) -> R,
    ) -> R {
        let vm = self.live.lock().unwrap();
        run(&vm.0, &vm.1[index])
    }
}
pub(super) type Catalog = BTreeMap<Vec<u8>, Arc<Library>>;
#[derive(Default)]
pub(super) struct VmCatalog(std::sync::Mutex<Option<(Vec<u8>, Arc<Catalog>)>>);
impl VmCatalog {
    fn read(&self, raw: Option<&[u8]>) -> io::Result<Arc<Catalog>> {
        let Some(raw) = raw else {
            return Ok(Arc::default());
        };
        let mut cache = self.0.lock().unwrap();
        if let Some((encoded, defs)) = cache.as_ref()
            && encoded == raw
        {
            return Ok(defs.clone());
        }
        let defs = Arc::new(deserialize(raw).map_err(io::Error::other)?);
        *cache = Some((raw.to_vec(), defs.clone()));
        Ok(defs)
    }
}

fn parse(source: &[u8]) -> Result<Arc<Library>, String> {
    let i = source
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("Invalid library metadata")?;
    let mut words = source[..i]
        .split(|b| b.is_ascii_whitespace())
        .filter(|s| !s.is_empty());
    if words.next() != Some(b"#!lua".as_slice()) {
        return Err("Missing library metadata".into());
    }
    let name = words
        .next()
        .and_then(|s| s.strip_prefix(b"name="))
        .ok_or("Library name was not given")?;
    if words.next().is_some()
        || name.is_empty()
        || !name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
    {
        return Err("Library names and function names can only contain letters, numbers, or underscores(_).".into());
    }
    let vm = Vm::new().map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    let mut funcs = Vec::new();
    for r in vm.library(&source[i..]).map_err(|e| e.to_string())? {
        entries.push(Function {
            name: r.name,
            description: r.description,
            flags: r.flags,
        });
        funcs.push(r.callback);
    }
    Ok(Arc::new(Library {
        name: name.to_vec(),
        source: Arc::from(source),
        entries,
        live: std::sync::Mutex::new((vm, funcs)),
    }))
}
fn add(catalog: &mut Catalog, library: Arc<Library>, replace: bool) -> Result<(), String> {
    if !replace && catalog.contains_key(&library.name) {
        return Err(format!(
            "Library '{}' already exists",
            String::from_utf8_lossy(&library.name)
        ));
    }
    for other in catalog.values().filter(|other| other.name != library.name) {
        for f in &library.entries {
            if other
                .entries
                .iter()
                .any(|x| x.name.eq_ignore_ascii_case(&f.name))
            {
                return Err(format!(
                    "Function {} already exists",
                    String::from_utf8_lossy(&f.name)
                ));
            }
        }
    }
    catalog.insert(library.name.clone(), library);
    Ok(())
}
pub(super) fn find(
    db: &impl Engine,
    cache: &VmCatalog,
    name: &[u8],
) -> io::Result<Option<Arc<Library>>> {
    Ok(db
        .get(CATALOG, |bytes| cache.read(bytes))??
        .values()
        .find(|lib| {
            lib.entries
                .iter()
                .any(|f| f.name.eq_ignore_ascii_case(name))
        })
        .cloned())
}
pub(super) fn command(
    db: &impl Engine,
    cache: &VmCatalog,
    a: Args<'_>,
    v: RespVersion,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let sub = a.get(1).unwrap_or_default();
    if sub.eq_ignore_ascii_case(b"KILL") && a.len() == 2 {
        error(out, "-NOTBUSY No scripts in execution right now.");
        return Ok(());
    }
    if sub.eq_ignore_ascii_case(b"DUMP")
        || sub.eq_ignore_ascii_case(b"LIST")
        || sub.eq_ignore_ascii_case(b"STATS")
    {
        let current = db.get(CATALOG, |bytes| cache.read(bytes))??;
        if sub.eq_ignore_ascii_case(b"DUMP") && a.len() == 2 {
            bulk(out, Some(&serialize(&current)));
            return Ok(());
        }
        if sub.eq_ignore_ascii_case(b"LIST") {
            list(&current, a, v, out);
            return Ok(());
        }
        if sub.eq_ignore_ascii_case(b"STATS") && a.len() == 2 {
            header(out, v, 2);
            bulk(out, Some(b"running_script"));
            out.extend_from_slice(resp::nil(v));
            bulk(out, Some(b"engines"));
            header(out, v, 1);
            bulk(out, Some(b"LUA"));
            header(out, v, 2);
            bulk(out, Some(b"libraries_count"));
            resp::int(out, current.len() as i64);
            bulk(out, Some(b"functions_count"));
            resp::int(out, current.values().map(|v| v.entries.len() as i64).sum());
            return Ok(());
        }
    }
    db.update(CATALOG, |original| {
        let defs = match cache.read(original.map(|row| row.value)) {
            Ok(defs) => defs,
            Err(e) => return (Change::Keep, Err(e)),
        };
        let mut next = (*defs).clone();

        let result: Result<Option<Vec<u8>>, String> = (|| {
            if sub.eq_ignore_ascii_case(b"LOAD")
                && (a.len() == 3 || (a.len() == 4 && a.at(2).eq_ignore_ascii_case(b"REPLACE")))
            {
                let lib = parse(a.at(a.len() - 1))?;
                let name = lib.name.clone();
                add(&mut next, lib, a.len() == 4)?;
                Ok(Some(name))
            } else if sub.eq_ignore_ascii_case(b"DELETE") && a.len() == 3 {
                next.remove(a.at(2)).ok_or("Library not found")?;
                Ok(None)
            } else if sub.eq_ignore_ascii_case(b"FLUSH")
                && (a.len() == 2
                    || (a.len() == 3
                        && [b"ASYNC".as_slice(), b"SYNC"]
                            .iter()
                            .any(|v| v.eq_ignore_ascii_case(a.at(2)))))
            {
                next.clear();
                Ok(None)
            } else if sub.eq_ignore_ascii_case(b"RESTORE") && (3..=4).contains(&a.len()) {
                let policy = a.get(3).unwrap_or(b"APPEND");
                if ![b"APPEND".as_slice(), b"FLUSH", b"REPLACE"]
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(policy))
                {
                    return Err(
                    "Wrong restore policy given, value should be either FLUSH, APPEND or REPLACE."
                        .into(),
                );
                }
                let incoming = deserialize(a.at(2))?;
                if policy.eq_ignore_ascii_case(b"FLUSH") {
                    next.clear();
                }
                for lib in incoming.into_values() {
                    add(&mut next, lib, policy.eq_ignore_ascii_case(b"REPLACE"))?;
                }
                Ok(None)
            } else if sub.eq_ignore_ascii_case(b"FLUSH") {
                Err("FUNCTION FLUSH only supports SYNC|ASYNC option".into())
            } else {
                Err("Unknown subcommand or wrong number of arguments for FUNCTION".into())
            }
        })();
        match result {
            Err(msg) => {
                err_text(out, "-ERR ", &msg);
                (Change::Keep, Ok(()))
            }
            Ok(name) => {
                let change = if next.is_empty() {
                    *cache.0.lock().unwrap() = None;
                    if original.is_some() {
                        Change::Delete
                    } else {
                        Change::Keep
                    }
                } else {
                    let bytes = serialize(&next);
                    if bytes.len() > resp::MAX_BULK {
                        error(out, "-ERR function libraries exceed storage limit");
                        return (Change::Keep, Ok(()));
                    }
                    *cache.0.lock().unwrap() = Some((bytes.clone(), Arc::new(next)));
                    Change::set(bytes)
                };
                if let Some(name) = name {
                    bulk(out, Some(&name));
                } else {
                    out.extend_from_slice(resp::OK);
                }
                (change, Ok(()))
            }
        }
    })?
}
fn header(out: &mut Vec<u8>, v: RespVersion, n: i64) {
    out.extend_from_slice(resp::numeric_line(
        &mut [0; 24],
        if v == RespVersion::Resp3 { b'%' } else { b'*' },
        if v == RespVersion::Resp3 { n } else { n * 2 },
    ));
}
fn list(c: &Catalog, a: Args<'_>, v: RespVersion, out: &mut Vec<u8>) {
    let (mut pattern, mut code) = (None, false);
    let mut args = a.tail(2);
    while let Some(x) = args.next() {
        if x.eq_ignore_ascii_case(b"WITHCODE") && !code {
            code = true;
        } else if x.eq_ignore_ascii_case(b"LIBRARYNAME") && pattern.is_none() {
            pattern = args.next();
            if pattern.is_none() {
                error(out, "-ERR library name argument was not given");
                return;
            }
        } else {
            error(out, "-ERR Unknown argument");
            return;
        }
    }
    let libs: Vec<_> = c
        .values()
        .filter(|lib| {
            pattern.is_none_or(|p| crate::commands::scan::config_pattern_matches(p, &lib.name))
        })
        .collect();
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', libs.len() as i64));
    for lib in libs {
        header(out, v, if code { 4 } else { 3 });
        bulk(out, Some(b"library_name"));
        bulk(out, Some(&lib.name));
        bulk(out, Some(b"engine"));
        bulk(out, Some(b"LUA"));
        bulk(out, Some(b"functions"));
        out.extend_from_slice(resp::numeric_line(
            &mut [0; 24],
            b'*',
            lib.entries.len() as i64,
        ));
        for f in &lib.entries {
            header(out, v, 3);
            bulk(out, Some(b"name"));
            bulk(out, Some(&f.name));
            bulk(out, Some(b"description"));
            if let Some(d) = &f.description {
                bulk(out, Some(d.as_bytes()));
            } else {
                out.extend_from_slice(resp::nil(v));
            }
            bulk(out, Some(b"flags"));
            out.extend_from_slice(resp::numeric_line(
                &mut [0; 24],
                if v == RespVersion::Resp3 { b'~' } else { b'*' },
                f.flags.len() as i64,
            ));
            for flag in &f.flags {
                out.push(b'+');
                out.extend_from_slice(flag.as_bytes());
                out.extend_from_slice(b"\r\n");
            }
        }
        if code {
            bulk(out, Some(b"library_code"));
            bulk(out, Some(&lib.source));
        }
    }
}
fn crc64(bytes: &[u8]) -> u64 {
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
fn serialize(c: &Catalog) -> Vec<u8> {
    let mut out = Vec::new();
    for lib in c.values() {
        out.push(245);
        let n = lib.source.len();
        if n < 64 {
            out.push(n as u8);
        } else if n < 16384 {
            out.extend_from_slice(&((n as u16) | 0x4000).to_be_bytes());
        } else {
            out.push(0x80);
            out.extend_from_slice(&(n as u32).to_be_bytes());
        }
        out.extend_from_slice(&lib.source);
    }
    out.extend_from_slice(&17_u16.to_le_bytes());
    let sum = crc64(&out);
    out.extend_from_slice(&sum.to_le_bytes());
    out
}
fn take<'a>(s: &mut &'a [u8], n: usize) -> Result<&'a [u8], String> {
    let (first, rest) = s.split_at_checked(n).ok_or("Unexpected end of payload")?;
    *s = rest;
    Ok(first)
}
fn length(s: &mut &[u8]) -> Result<usize, String> {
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
fn lzf(mut input: &[u8], size: usize) -> Result<Vec<u8>, String> {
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
fn deserialize(bytes: &[u8]) -> Result<Catalog, String> {
    let Some((body, tail)) = bytes.split_last_chunk::<10>() else {
        return Err("DUMP payload version or checksum are wrong".into());
    };
    if u16::from_le_bytes(tail[..2].try_into().unwrap()) > 17
        || crc64(&bytes[..bytes.len() - 8]) != u64::from_le_bytes(tail[2..].try_into().unwrap())
    {
        return Err("DUMP payload version or checksum are wrong".into());
    }
    let mut input = body;
    let mut out = Catalog::new();
    let mut total = 0;
    while !input.is_empty() {
        if take(&mut input, 1)? != [245] {
            return Err("Invalid opcode in function payload".into());
        }
        let raw;
        let source = if input.first() == Some(&0xc3) {
            take(&mut input, 1)?;
            let compressed = length(&mut input)?;
            let size = length(&mut input)?;
            if size > resp::MAX_BULK - total {
                return Err("Invalid library size".into());
            }
            raw = lzf(take(&mut input, compressed)?, size)?;
            &raw[..]
        } else {
            let n = length(&mut input)?;
            take(&mut input, n)?
        };
        total += source.len();
        if total > resp::MAX_BULK {
            return Err("Invalid library size".into());
        }
        add(&mut out, parse(source)?, false)?;
    }
    Ok(out)
}
