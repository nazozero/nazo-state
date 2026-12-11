//! Function libraries use one service-private physical key. A logical key
//! starting with ff always has a nine-byte DB prefix, including in DB zero.
use super::{
    err_text,
    vm::{Bootstrap, Vm},
};
pub(crate) use crate::function_catalog::KEY as CATALOG;
use crate::{
    engine::Engine,
    resp::{self, Args, bulk, error},
    resp_codec::RespVersion,
};
use nazo_state::Change;
use std::{borrow::Cow, collections::BTreeMap, io, sync::Arc};
pub(super) struct Library {
    name: Vec<u8>,
    source: Arc<[u8]>,
    entries: Vec<Function>,
    live: std::sync::Mutex<(Vm, Vec<super::vm::Function>)>,
}
#[derive(Clone)]
struct Function {
    name: Vec<u8>,
    description: Option<String>,
    flags: Vec<String>,
}
impl Library {
    pub(super) fn select(&self, name: &[u8]) -> Option<(usize, super::Flags)> {
        self.entries
            .iter()
            .enumerate()
            .find(|(_, f)| f.name.eq_ignore_ascii_case(name))
            .map(|(index, f)| {
                (
                    index,
                    super::Flags::function(&f.flags).expect("validated function flags"),
                )
            })
    }
    pub(super) fn with_function<R>(
        &self,
        index: usize,
        run: impl FnOnce(&Vm, &super::vm::Function) -> R,
    ) -> R {
        let vm = self.live.lock().unwrap();
        run(&vm.0, &vm.1[index])
    }
}
pub(super) type Catalog = BTreeMap<Vec<u8>, Arc<Library>>;
#[derive(Default)]
pub(super) struct VmCatalog(
    std::sync::Mutex<Option<(Vec<u8>, Arc<Catalog>)>>,
    std::sync::OnceLock<Arc<nazo_lua_libraries::Config>>,
    std::sync::OnceLock<Arc<super::vm::Random>>,
    Bootstrap,
);
impl VmCatalog {
    pub(super) fn bootstrap(&self) -> &Bootstrap {
        &self.3
    }
    pub(super) fn random(&self) -> Arc<super::vm::Random> {
        self.2.get_or_init(Default::default).clone()
    }
    fn config(&self) -> Arc<nazo_lua_libraries::Config> {
        self.1.get_or_init(Default::default).clone()
    }
    fn reset_config(&self) {
        if let Some(config) = self.1.get() {
            config.reset();
        }
    }
    pub(super) fn counts(&self) -> (usize, usize) {
        let cache = self.0.lock().unwrap();
        cache.as_ref().map_or((0, 0), |(_, catalog)| {
            (
                catalog.len(),
                catalog.values().map(|library| library.entries.len()).sum(),
            )
        })
    }
    pub(super) fn reset(&self) {
        *self.0.lock().unwrap() = None;
        self.reset_config();
    }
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
        let defs = Arc::new(
            deserialize(raw, self.config(), self.random(), self.bootstrap())
                .map_err(io::Error::other)?,
        );
        *cache = Some((raw.to_vec(), defs.clone()));
        Ok(defs)
    }
}

fn parse(
    source: &[u8],
    config: Arc<nazo_lua_libraries::Config>,
    random: Arc<super::vm::Random>,
    bootstrap: &Bootstrap,
) -> Result<Arc<Library>, String> {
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
    let vm = Vm::with_config(config, random, bootstrap).map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    let mut funcs = Vec::new();
    for r in vm.library(&source[i..]).map_err(|e| {
        if e.syntax {
            return format!("Error compiling function: {}", e.message);
        }
        let line = e
            .trace
            .match_indices("user_function:")
            .find_map(|(pos, _)| {
                let tail = &e.trace[pos + "user_function:".len()..];
                let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
                (digits > 0).then(|| &tail[..digits])
            })
            .unwrap_or("1");
        let message =
            if e.message.contains("user_function:") || e.message == "FUNCTION LOAD timeout" {
                e.message.clone()
            } else {
                format!("user_function:{line}: {}", e.message)
            };
        format!("Error registering functions: ERR {message}")
    })? {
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
) -> io::Result<bool> {
    if crate::commands::builtin_help(a, out) {
        return Ok(false);
    }
    if !crate::commands::validate_family(a, out) {
        return Ok(false);
    }
    let sub = a.get(1).unwrap_or_default();
    if sub.eq_ignore_ascii_case(b"KILL") && a.len() == 2 {
        error(out, "-NOTBUSY No scripts in execution right now.");
        return Ok(false);
    }
    if sub.eq_ignore_ascii_case(b"DUMP")
        || sub.eq_ignore_ascii_case(b"LIST")
        || sub.eq_ignore_ascii_case(b"STATS")
    {
        let current = db.get(CATALOG, |bytes| cache.read(bytes))??;
        if sub.eq_ignore_ascii_case(b"DUMP") && a.len() == 2 {
            bulk(out, Some(&serialize(&current)));
            return Ok(false);
        }
        if sub.eq_ignore_ascii_case(b"LIST") {
            list(&current, a, v, out);
            return Ok(false);
        }
        if sub.eq_ignore_ascii_case(b"STATS") && a.len() == 2 {
            header(out, v, 2);
            bulk(out, Some(b"running_script"));
            out.extend_from_slice(resp::nil(v));
            engines(
                out,
                v,
                (
                    current.len(),
                    current.values().map(|library| library.entries.len()).sum(),
                ),
            );
            return Ok(false);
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
                let lib = parse(
                    a.at(a.len() - 1),
                    cache.config(),
                    cache.random(),
                    cache.bootstrap(),
                )?;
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
                let incoming =
                    deserialize(a.at(2), cache.config(), cache.random(), cache.bootstrap())?;
                if policy.eq_ignore_ascii_case(b"FLUSH") {
                    next.clear();
                }
                for lib in incoming.into_values() {
                    add(&mut next, lib, policy.eq_ignore_ascii_case(b"REPLACE"))?;
                }
                Ok(None)
            } else if sub.eq_ignore_ascii_case(b"LOAD") {
                Err(format!(
                    "Unknown option given: {}",
                    String::from_utf8_lossy(a.at(2))
                ))
            } else if sub.eq_ignore_ascii_case(b"FLUSH") && a.len() == 3 {
                Err("FUNCTION FLUSH only supports SYNC|ASYNC option".into())
            } else {
                Err(format!(
                    "unknown subcommand or wrong number of arguments for '{}'. Try FUNCTION HELP.",
                    String::from_utf8_lossy(sub),
                ))
            }
        })();
        match result {
            Err(msg) => {
                err_text(out, "-ERR ", &msg);
                (Change::Keep, Ok(false))
            }
            Ok(name) => {
                if sub.eq_ignore_ascii_case(b"FLUSH") {
                    cache.reset_config();
                }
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
                        return (Change::Keep, Ok(false));
                    }
                    *cache.0.lock().unwrap() = Some((bytes.clone(), Arc::new(next)));
                    Change::set(bytes)
                };
                if let Some(name) = name {
                    bulk(out, Some(&name));
                } else {
                    out.extend_from_slice(resp::OK);
                }
                (change, Ok(true))
            }
        }
    })?
}
pub(super) fn header(out: &mut Vec<u8>, v: RespVersion, n: i64) {
    out.extend_from_slice(resp::numeric_line(
        &mut [0; 24],
        if v == RespVersion::Resp3 { b'%' } else { b'*' },
        if v == RespVersion::Resp3 { n } else { n * 2 },
    ));
}
pub(super) fn engines(out: &mut Vec<u8>, v: RespVersion, (libraries, functions): (usize, usize)) {
    bulk(out, Some(b"engines"));
    header(out, v, 1);
    bulk(out, Some(b"LUA"));
    header(out, v, 2);
    bulk(out, Some(b"libraries_count"));
    resp::int(out, libraries as i64);
    bulk(out, Some(b"functions_count"));
    resp::int(out, functions as i64);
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
            err_text(out, "-ERR Unknown argument ", &String::from_utf8_lossy(x));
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
use crate::rdb::{crc64, length, lzf, take};

/// An isolated catalog for full synchronization. Loading source may execute
/// library initialization, so both the VMs and codec settings must remain
/// private until every RDB record has been validated and storage publishes.
#[derive(Default)]
pub(crate) struct Snapshot {
    libraries: Catalog,
    config: Arc<nazo_lua_libraries::Config>,
    random: Arc<super::vm::Random>,
    bootstrap: Bootstrap,
    source_bytes: usize,
}
impl Snapshot {
    pub(crate) fn load(&mut self, source: &[u8]) -> Result<(), String> {
        self.source_bytes = self
            .source_bytes
            .checked_add(source.len())
            .filter(|&n| n <= resp::MAX_BULK)
            .ok_or("Invalid library size")?;
        add(
            &mut self.libraries,
            parse(
                source,
                self.config.clone(),
                self.random.clone(),
                &self.bootstrap,
            )?,
            false,
        )
    }
    pub(crate) fn finish(self) -> Result<Option<Vec<u8>>, String> {
        if self.libraries.is_empty() {
            return Ok(None);
        }
        let bytes = serialize(&self.libraries);
        if bytes.len() > resp::MAX_BULK {
            return Err("function libraries exceed storage limit".into());
        }
        Ok(Some(bytes))
    }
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
fn payload_body(bytes: &[u8]) -> Result<&[u8], String> {
    let Some((body, tail)) = bytes.split_last_chunk::<10>() else {
        return Err("DUMP payload version or checksum are wrong".into());
    };
    if u16::from_le_bytes(tail[..2].try_into().unwrap()) > 17
        || crc64(&bytes[..bytes.len() - 8]) != u64::from_le_bytes(tail[2..].try_into().unwrap())
    {
        return Err("DUMP payload version or checksum are wrong".into());
    }
    Ok(body)
}
fn source<'a>(input: &mut &'a [u8], total: &mut usize) -> Result<Cow<'a, [u8]>, String> {
    if take(input, 1)? != [245] {
        return Err("Invalid opcode in function payload".into());
    }
    let source = if input.first() == Some(&0xc3) {
        take(input, 1)?;
        let compressed = length(input)?;
        let size = length(input)?;
        if size > resp::MAX_BULK - *total {
            return Err("Invalid library size".into());
        }
        Cow::Owned(lzf(take(input, compressed)?, size)?)
    } else {
        let n = length(input)?;
        Cow::Borrowed(take(input, n)?)
    };
    *total = total
        .checked_add(source.len())
        .ok_or("Invalid library size")?;
    if *total > resp::MAX_BULK {
        return Err("Invalid library size".into());
    }
    Ok(source)
}
/// Redis FUNCTION DUMP contains the same FUNCTION2 records as a full RDB,
/// followed by its version and checksum. Validate framing without rerunning
/// library initialization during ordinary replication snapshot scans.
pub(crate) fn rdb_body(bytes: &[u8]) -> Result<&[u8], String> {
    let body = payload_body(bytes)?;
    let mut input = body;
    let mut total = 0;
    while !input.is_empty() {
        source(&mut input, &mut total)?;
    }
    Ok(body)
}
fn deserialize(
    bytes: &[u8],
    config: Arc<nazo_lua_libraries::Config>,
    random: Arc<super::vm::Random>,
    bootstrap: &Bootstrap,
) -> Result<Catalog, String> {
    let mut input = payload_body(bytes)?;
    let mut out = Catalog::new();
    let mut total = 0;
    while !input.is_empty() {
        add(
            &mut out,
            parse(
                &source(&mut input, &mut total)?,
                config.clone(),
                random.clone(),
                bootstrap,
            )?,
            false,
        )?;
    }
    Ok(out)
}

#[cfg(test)]
#[path = "library_resource_tests.rs"]
mod resource_tests;
