//! Redis Lua command admission, transient script cache and atomic script execution.
mod library;
mod vm;
use crate::{
    engine::Engine,
    pipeline::Staged,
    resp::{self, Args, bulk, error},
    resp_codec::RespVersion,
    session::Waiters,
    transaction::AtomicRows,
};
use nazo_state::{Codec, DatabaseId, DecimalI64};
use sha1::{Digest, Sha1};
use std::{
    collections::{HashMap, VecDeque},
    io,
    sync::{Arc, Mutex},
    time::Instant,
};

pub(super) use library::CATALOG;
use library::VmCatalog;
#[derive(Default)]
pub(super) struct Scripts {
    // All cached chunks are source text. An EVAL entry is eligible for Redis's
    // 500-entry LRU; an explicitly SCRIPT LOADed entry survives eviction.
    cache: Mutex<Cache>,
    functions: VmCatalog,
    active: Mutex<Vec<(bool, std::sync::Weak<Running>)>>,
}
#[derive(Default)]
struct Cache {
    source: HashMap<String, Arc<[u8]>>,
    lru: VecDeque<String>,
}
// A kill and the first write must agree on one order. Scripts with earlier
// writes retain those effects on ordinary Lua errors (as in Redis).
pub(super) struct Running(std::sync::atomic::AtomicU8, Mutex<Instant>);
impl Default for Running {
    fn default() -> Self {
        Self(
            std::sync::atomic::AtomicU8::new(0),
            Mutex::new(Instant::now()),
        )
    }
}
impl Running {
    fn timed_out(&self) -> bool {
        self.1.lock().unwrap().elapsed() >= std::time::Duration::from_secs(5)
    }
    fn check(&self) -> mlua::Result<()> {
        if self.0.load(std::sync::atomic::Ordering::Acquire) == 2 {
            Err(mlua::Error::runtime(
                "Script killed by user with SCRIPT KILL...",
            ))
        } else {
            Ok(())
        }
    }
    fn write(&self) -> mlua::Result<()> {
        match self.0.compare_exchange(
            0,
            1,
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
        ) {
            Ok(_) | Err(1) => Ok(()),
            _ => self.check(),
        }
    }
}
impl Scripts {
    fn track(&self, running: &Arc<Running>, function: bool) {
        let mut list = self.active.lock().unwrap();
        list.retain(|(_, w)| {
            w.upgrade().is_some_and(|r| {
                !Arc::ptr_eq(&r, running) && r.0.load(std::sync::atomic::Ordering::Acquire) != 3
            })
        });
        running.0.store(0, std::sync::atomic::Ordering::Release);
        *running.1.lock().unwrap() = Instant::now();
        list.push((function, Arc::downgrade(running)));
    }
    fn kill(&self, function: bool, out: &mut Vec<u8>) {
        let list = self.active.lock().unwrap();
        let mut other = false;
        for (kind, handle) in list.iter() {
            let Some(active) = handle.upgrade() else {
                continue;
            };
            if active.0.load(std::sync::atomic::Ordering::Acquire) == 3 {
                continue;
            }
            if *kind != function {
                other = true;
                continue;
            }
            match active.0.compare_exchange(
                0,
                2,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
            ) {
                Ok(_) | Err(2) => out.extend_from_slice(resp::OK),
                Err(1) => error(
                    out,
                    "-UNKILLABLE Sorry the script already executed write commands against the dataset. You can either wait the script termination or kill the server in a hard way using the SHUTDOWN NOSAVE command.",
                ),
                Err(_) => continue,
            }
            return;
        }
        let message = if other && function {
            "-BUSY Redis is busy running a script. You can only call SCRIPT KILL or SHUTDOWN NOSAVE."
        } else if other {
            "-BUSY Redis is busy running a script. You can only call FUNCTION KILL or SHUTDOWN NOSAVE."
        } else {
            "-NOTBUSY No scripts in execution right now."
        };
        error(out, message);
    }
}
fn digest(source: &[u8]) -> String {
    format!("{:x}", Sha1::digest(source))
}
impl Scripts {
    fn remember(&self, hash: &str, code: &[u8], pin: bool) {
        let mut cache = self.cache.lock().unwrap();
        let position = cache.lru.iter().position(|v| v == hash);
        let seen = cache.source.contains_key(hash);
        if let Some(i) = position {
            cache.lru.remove(i);
        }
        if !seen {
            cache.source.insert(hash.to_owned(), Arc::from(code));
        }
        if !pin && (!seen || position.is_some()) {
            cache.lru.push_back(hash.to_owned());
            if cache.lru.len() > 500
                && let Some(old) = cache.lru.pop_front()
            {
                cache.source.remove(&old);
            }
        }
    }
    fn lookup(&self, raw: &[u8]) -> Option<Arc<[u8]>> {
        let hash = std::str::from_utf8(raw).ok()?.to_ascii_lowercase();
        let mut c = self.cache.lock().unwrap();
        if let Some(i) = c.lru.iter().position(|v| v == &hash) {
            let h = c.lru.remove(i)?;
            c.lru.push_back(h);
        }
        c.source.get(&hash).cloned()
    }
}
pub(super) fn invoked(verb: &[u8]) -> bool {
    matches!(
        verb.first().map(u8::to_ascii_uppercase),
        Some(b'E' | b'F' | b'S')
    ) && [
        b"EVAL".as_slice(),
        b"EVALSHA",
        b"EVAL_RO",
        b"EVALSHA_RO",
        b"SCRIPT",
        b"FUNCTION",
        b"FCALL",
        b"FCALL_RO",
    ]
    .iter()
    .any(|s| verb.eq_ignore_ascii_case(s))
}
pub(super) fn numkeys(a: Args<'_>) -> Result<usize, &'static str> {
    if a.len() < 3 {
        return Err("-ERR wrong number of arguments");
    }
    let n =
        DecimalI64::decode(a.at(2)).map_err(|_| "-ERR value is not an integer or out of range")?;
    let n = usize::try_from(n).map_err(|_| "-ERR Number of keys can't be negative")?;
    if n > a.len() - 3 {
        return Err("-ERR Number of keys can't be greater than number of args");
    }
    Ok(n)
}
fn err_text(out: &mut Vec<u8>, prefix: &str, detail: &str) {
    out.extend_from_slice(prefix.as_bytes());
    out.extend(
        detail
            .lines()
            .next()
            .unwrap_or(detail)
            .bytes()
            .map(|b| if matches!(b, b'\r' | b'\n') { b' ' } else { b }),
    );
    out.extend_from_slice(b"\r\n");
}
fn compile_message(e: &mlua::Error) -> String {
    if let mlua::Error::SyntaxError { message, .. } = e {
        message.to_owned()
    } else {
        e.to_string()
    }
}
fn runtime_message(e: &mlua::Error, name: &str) -> String {
    let trace = e.to_string();
    let line = trace
        .match_indices("user_script:")
        .find_map(|(pos, _)| {
            let start = pos + "user_script:".len();
            let digits = trace[start..]
                .bytes()
                .take_while(|b| b.is_ascii_digit())
                .count();
            (digits > 0).then(|| &trace[start..start + digits])
        })
        .unwrap_or("1");
    let mut inner = e;
    while let Some(cause) = inner.parent() {
        inner = cause;
    }
    let msg = match inner {
        mlua::Error::RuntimeError(s) => s.to_owned(),
        other => other.to_string(),
    };
    let first = msg.lines().next().unwrap_or(&msg);
    let body = first.strip_prefix("ERR ").unwrap_or(first);
    if body.starts_with("Script attempted to access nonexistent global variable") {
        format!("user_script:{line}: {body} script: {name}, on @user_script:{line}.")
    } else {
        format!("{body} script: {name}, on @user_script:{line}.")
    }
}
fn arity(out: &mut Vec<u8>, family: &str, sub: Option<&[u8]>) {
    let mut name = family.to_owned();
    if let Some(v) = sub {
        name.push('|');
        name.push_str(&String::from_utf8_lossy(v).to_ascii_lowercase());
    }
    err_text(
        out,
        "-ERR ",
        &format!("wrong number of arguments for '{name}' command"),
    );
}
fn script_command(cache: &Scripts, a: Args<'_>, out: &mut Vec<u8>) {
    let sub = a.get(1).unwrap_or_default();
    if sub.eq_ignore_ascii_case(b"LOAD") && a.len() == 3 {
        let source = a.at(2);
        let hash = digest(source);
        match vm::Vm::new().and_then(|vm| vm.compile(strip_header(source).0)) {
            Ok(_) => {
                cache.remember(&hash, source, true);
                bulk(out, Some(hash.as_bytes()));
            }
            Err(e) => err_text(
                out,
                "-ERR Error compiling script (new function): ",
                &compile_message(&e),
            ),
        }
    } else if sub.eq_ignore_ascii_case(b"EXISTS") && a.len() >= 3 {
        out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', (a.len() - 2) as i64));
        let c = cache.cache.lock().unwrap();
        for h in a.tail(2) {
            let yes = std::str::from_utf8(h).is_ok_and(|h| c.source.contains_key(h));
            resp::int(out, yes as i64);
        }
    } else if sub.eq_ignore_ascii_case(b"FLUSH")
        && (a.len() == 2
            || (a.len() == 3
                && [b"SYNC".as_slice(), b"ASYNC"]
                    .iter()
                    .any(|v| v.eq_ignore_ascii_case(a.at(2)))))
    {
        *cache.cache.lock().unwrap() = Cache::default();
        out.extend_from_slice(resp::OK);
    } else if sub.eq_ignore_ascii_case(b"KILL") && a.len() == 2 {
        cache.kill(false, out);
    } else if sub.eq_ignore_ascii_case(b"FLUSH") {
        error(out, "-ERR SCRIPT FLUSH only support SYNC|ASYNC option");
    } else if sub.eq_ignore_ascii_case(b"DEBUG")
        && a.get(2).is_some_and(|v| v.eq_ignore_ascii_case(b"NO"))
        && a.len() == 3
    {
        out.extend_from_slice(resp::OK);
    } else if [b"LOAD".as_slice(), b"EXISTS", b"KILL", b"DEBUG", b"HELP"]
        .iter()
        .any(|v| v.eq_ignore_ascii_case(sub))
    {
        arity(out, "script", Some(sub));
    } else if a.len() < 2 {
        arity(out, "script", None);
    } else {
        err_text(
            out,
            "-ERR ",
            &format!(
                "unknown subcommand '{}'. Try SCRIPT HELP.",
                String::from_utf8_lossy(sub)
            ),
        );
    }
}
fn strip_header(source: &[u8]) -> (&[u8], bool) {
    if source.starts_with(b"#!lua")
        && let Some(i) = source.iter().position(|b| *b == b'\n')
    {
        let readonly = source[..i]
            .split(|&b| b == b' ')
            .filter_map(|s| s.strip_prefix(b"flags="))
            .any(|flags| flags.split(|&b| b == b',').any(|f| f == b"no-writes"));
        return (&source[i..], readonly);
    }
    (source, false)
}
enum Program {
    Eval(vm::Vm, mlua::Function),
    Library(Arc<library::Library>, usize),
}
pub(super) struct Prepared {
    program: Program,
    read_only: bool,
    name: String,
}
impl Prepared {
    fn new(
        cache: &Scripts,
        a: Args<'_>,
        registry: Option<Arc<library::Library>>,
        out: &mut Vec<u8>,
    ) -> Option<Self> {
        let verb = a.at(0).to_ascii_uppercase();
        let ro = verb.ends_with(b"_RO");
        if let Some(definition) = registry {
            let (index, flags) = definition.select(a.at(1))?;
            if ro && !flags {
                error(
                    out,
                    "-ERR Can not execute a script with write flag using *_ro command.",
                );
                return None;
            }
            return Some(Self {
                program: Program::Library(definition, index),
                read_only: flags,
                name: String::from_utf8_lossy(a.at(1)).into_owned(),
            });
        }
        let from_cache = verb.starts_with(b"EVALSHA");
        let stored;
        let code = if from_cache {
            let Some(s) = cache.lookup(a.at(1)) else {
                error(out, "-NOSCRIPT No matching script. Please use EVAL.");
                return None;
            };
            stored = s;
            &stored[..]
        } else {
            a.at(1)
        };
        let (body, flags) = strip_header(code);
        let result = vm::Vm::new().and_then(|vm| {
            let func = vm.compile(body)?;
            Ok((vm, func))
        });
        match result {
            Ok((vm, func)) => {
                let name = digest(code);
                if !from_cache {
                    cache.remember(&name, code, false);
                }
                Some(Self {
                    program: Program::Eval(vm, func),
                    read_only: ro || flags,
                    name,
                })
            }
            Err(e) => {
                err_text(
                    out,
                    "-ERR Error compiling script (new function): ",
                    &compile_message(&e),
                );
                None
            }
        }
    }
    fn run(
        &self,
        cache: &Scripts,
        db: &impl Engine,
        a: Args<'_>,
        n: usize,
        ver: RespVersion,
        out: &mut Vec<u8>,
    ) -> Option<Vec<u8>> {
        let keys = a.tail(3).take(n).collect::<Vec<_>>();
        let argv = a.tail(3 + n).collect::<Vec<_>>();
        let missing = std::cell::RefCell::new(None);
        let function = matches!(self.program, Program::Library(..));
        let invoke = |vm: &vm::Vm, func: &mlua::Function| {
            cache.track(&vm.running, function);
            let result = vm.invoke(
                func,
                (&keys, &argv),
                db,
                vm::Mode {
                    readonly: self.read_only,
                    client: ver,
                    function,
                },
                &missing,
            );
            let stopped = vm.running.0.swap(3, std::sync::atomic::Ordering::AcqRel);
            if stopped == 2 {
                Err(mlua::Error::runtime(
                    "Script killed by user with SCRIPT KILL...",
                ))
            } else {
                result
            }
        };
        let reply = match &self.program {
            Program::Eval(vm, func) => invoke(vm, func),
            Program::Library(lib, index) => lib.with_function(*index, invoke),
        };
        match reply {
            Ok(response) => out.extend(response),
            Err(e) => err_text(out, "-ERR ", &runtime_message(&e, &self.name)),
        }
        // Function upvalues are shared by calls to the same library. A
        // speculative rerun would advance those Lua-side effects twice.
        if function { None } else { missing.into_inner() }
    }
}

pub(super) fn run<E: Engine>(
    db: &E,
    id: DatabaseId,
    a: Args<'_>,
    ver: RespVersion,
    waiters: &Waiters,
    out: &mut Vec<u8>,
) -> io::Result<bool> {
    let verb = a.at(0);
    if !invoked(verb) {
        return Ok(false);
    }
    if verb.eq_ignore_ascii_case(b"SCRIPT") {
        script_command(&waiters.scripts, a, out);
        return Ok(true);
    }
    if verb.eq_ignore_ascii_case(b"FUNCTION") {
        if a.get(1).is_some_and(|s| s.eq_ignore_ascii_case(b"KILL")) && a.len() == 2 {
            waiters.scripts.kill(true, out);
        } else {
            library::command(db, &waiters.scripts.functions, a, ver, out)?;
        }
        return Ok(true);
    }
    if a.len() < 3 {
        arity(
            out,
            &String::from_utf8_lossy(verb).to_ascii_lowercase(),
            None,
        );
        return Ok(true);
    }
    let n = match numkeys(a) {
        Ok(n) => n,
        Err(e) => {
            error(out, e);
            return Ok(true);
        }
    };
    if !E::ATOMIC_COMMANDS {
        error(out, "-ERR scripts require atomic commands");
        return Ok(true);
    }
    let is_function = verb
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"FCALL"));
    let library = if is_function {
        let found = library::find(db, &waiters.scripts.functions, a.at(1))?;
        if found.is_none() {
            error(out, "-ERR Function not found");
            return Ok(true);
        }
        found
    } else {
        None
    };
    let mut discovered = Vec::<Vec<u8>>::new();
    loop {
        // A standalone Redis script can compute a key outside KEYS. Re-evaluate
        // on the expanded lock set only when that happens. No speculative edit,
        // reply, or wake is published. A fresh VM also discards script-local state.
        let Some(program) = Prepared::new(&waiters.scripts, a, library.clone(), out) else {
            return Ok(true);
        };
        let mut keys = a
            .tail(3)
            .take(n)
            .chain(discovered.iter().map(Vec::as_slice))
            .collect::<Vec<_>>();
        keys.sort_unstable();
        keys.dedup();
        if keys.len() > nazo_state::MAX_WRITE_KEYS {
            error(out, "-ERR script exceeds atomic key limit");
            return Ok(true);
        }
        let mut reply = Vec::new();
        let (pending_key, mut wakes) = id.with_keys(&keys, |physical| {
            db.commit_commands(physical, |original| {
                let mut rows = AtomicRows::new(original, Instant::now());
                let staged = Staged::new(&keys, &mut rows);
                if let Some(key) = program.run(&waiters.scripts, &staged, a, n, ver, &mut reply) {
                    return Ok((
                        (0..original.len())
                            .map(|_| nazo_state::Change::Keep.into())
                            .collect(),
                        (Some(key), 0),
                    ));
                }
                Ok((rows.changes, (None, rows.list_pushes)))
            })
        })?;
        if let Some(key) = pending_key {
            discovered.push(key);
            continue;
        }
        while wakes != 0 {
            let i = wakes.trailing_zeros() as usize;
            waiters.lists.pushed(id, keys[i]);
            wakes &= wakes - 1;
        }
        out.extend(reply);
        return Ok(true);
    }
}

pub(super) fn uses_functions(verb: &[u8]) -> bool {
    verb.eq_ignore_ascii_case(b"FUNCTION")
        || verb.eq_ignore_ascii_case(b"FCALL")
        || verb.eq_ignore_ascii_case(b"FCALL_RO")
}
pub(super) fn staged_library(
    db: &impl Engine,
    a: Args<'_>,
    cache: &Scripts,
    v: RespVersion,
    out: &mut Vec<u8>,
) -> io::Result<Option<Prepared>> {
    if a.at(0).eq_ignore_ascii_case(b"FUNCTION") {
        if a.get(1).is_some_and(|s| s.eq_ignore_ascii_case(b"KILL")) && a.len() == 2 {
            cache.kill(true, out);
        } else {
            library::command(db, &cache.functions, a, v, out)?;
        }
        return Ok(None);
    }
    if let Err(e) = numkeys(a) {
        error(out, e);
        return Ok(None);
    }
    let Some(definition) = library::find(db, &cache.functions, a.at(1))? else {
        error(out, "-ERR Function not found");
        return Ok(None);
    };
    Ok(Prepared::new(cache, a, Some(definition), out))
}
pub(super) fn eval_staged(
    db: &impl Engine,
    a: Args<'_>,
    cache: &Scripts,
    v: RespVersion,
    prepared: Option<Prepared>,
    out: &mut Vec<u8>,
) -> Option<Vec<u8>> {
    if a.at(0).eq_ignore_ascii_case(b"SCRIPT") {
        script_command(cache, a, out);
        return None;
    }
    let n = match numkeys(a) {
        Ok(n) => n,
        Err(e) => {
            error(out, e);
            return None;
        }
    };
    let program = if let Some(p) = prepared {
        p
    } else {
        Prepared::new(cache, a, None, out)?
    };
    program.run(cache, db, a, n, v, out)
}

// Redis 8.12.0 COMMAND flags. PFCOUNT and PUBLISH are potential writes in scripts.
fn permitted(name: &[u8], readonly: bool) -> bool {
    let name = name.to_ascii_uppercase();
    !matches!(
        name.as_slice(),
        b"AUTH"
            | b"BGREWRITEAOF"
            | b"BGSAVE"
            | b"DEBUG"
            | b"DISCARD"
            | b"EVAL"
            | b"EVALSHA"
            | b"EVALSHA_RO"
            | b"EVAL_RO"
            | b"EXEC"
            | b"FAILOVER"
            | b"FCALL"
            | b"FCALL_RO"
            | b"HELLO"
            | b"MONITOR"
            | b"MULTI"
            | b"NZCHECKPOINT"
            | b"NZSWEEP"
            | b"NZSYNC"
            | b"PSUBSCRIBE"
            | b"PSYNC"
            | b"PUNSUBSCRIBE"
            | b"QUIT"
            | b"REPLCONF"
            | b"REPLICAOF"
            | b"RESET"
            | b"ROLE"
            | b"SAVE"
            | b"SEARCH.CLUSTERINFO"
            | b"SEARCH.CLUSTERREFRESH"
            | b"SHUTDOWN"
            | b"SLAVEOF"
            | b"SSUBSCRIBE"
            | b"SUBSCRIBE"
            | b"SUNSUBSCRIBE"
            | b"SYNC"
            | b"TIMESERIES.CLUSTERSET"
            | b"TIMESERIES.REFRESHCLUSTER"
            | b"UNSUBSCRIBE"
            | b"UNWATCH"
            | b"WATCH"
    ) && (!readonly
        || !matches!(
            name.as_slice(),
            b"APPEND"
                | b"ARDEL"
                | b"ARDELRANGE"
                | b"ARINSERT"
                | b"ARMSET"
                | b"ARRING"
                | b"ARSEEK"
                | b"ARSET"
                | b"BF.ADD"
                | b"BF.INSERT"
                | b"BF.LOADCHUNK"
                | b"BF.MADD"
                | b"BF.RESERVE"
                | b"BITFIELD"
                | b"BITOP"
                | b"BLMOVE"
                | b"BLMOVEM"
                | b"BLMPOP"
                | b"BLPOP"
                | b"BRPOP"
                | b"BRPOPLPUSH"
                | b"BZMOVE"
                | b"BZMPOP"
                | b"BZPOPMAX"
                | b"BZPOPMIN"
                | b"CF.ADD"
                | b"CF.ADDNX"
                | b"CF.DEL"
                | b"CF.INSERT"
                | b"CF.INSERTNX"
                | b"CF.LOADCHUNK"
                | b"CF.RESERVE"
                | b"CMS.INCRBY"
                | b"CMS.INITBYDIM"
                | b"CMS.INITBYPROB"
                | b"CMS.MERGE"
                | b"COPY"
                | b"DECR"
                | b"DECRBY"
                | b"DEL"
                | b"DELEX"
                | b"EXPIRE"
                | b"EXPIREAT"
                | b"FLUSHALL"
                | b"FLUSHDB"
                | b"FT.ADD"
                | b"FT.ALIASADD"
                | b"FT.ALIASDEL"
                | b"FT.ALIASUPDATE"
                | b"FT.ALTER"
                | b"FT.CREATE"
                | b"FT.DEL"
                | b"FT.DICTADD"
                | b"FT.DICTDEL"
                | b"FT.DROP"
                | b"FT.DROPINDEX"
                | b"FT.SAFEADD"
                | b"FT.SUGADD"
                | b"FT.SUGDEL"
                | b"FT.SYNADD"
                | b"FT.SYNUPDATE"
                | b"FT._ALIASADDIFNX"
                | b"FT._ALIASDELIFX"
                | b"FT._ALTERIFNX"
                | b"FT._CREATEIFNX"
                | b"FT._DROPIFX"
                | b"FT._DROPINDEXIFX"
                | b"GEOADD"
                | b"GEORADIUS"
                | b"GEORADIUSBYMEMBER"
                | b"GEOSEARCHSTORE"
                | b"GETDEL"
                | b"GETEX"
                | b"GETSET"
                | b"HDEL"
                | b"HEXPIRE"
                | b"HEXPIREAT"
                | b"HGETDEL"
                | b"HGETEX"
                | b"HINCRBY"
                | b"HINCRBYFLOAT"
                | b"HMSET"
                | b"HPERSIST"
                | b"HPEXPIRE"
                | b"HPEXPIREAT"
                | b"HSET"
                | b"HSETEX"
                | b"HSETNX"
                | b"INCR"
                | b"INCRBY"
                | b"INCRBYFLOAT"
                | b"INCREX"
                | b"JSON.ARRAPPEND"
                | b"JSON.ARRINSERT"
                | b"JSON.ARRPOP"
                | b"JSON.ARRTRIM"
                | b"JSON.CLEAR"
                | b"JSON.DEL"
                | b"JSON.FORGET"
                | b"JSON.MERGE"
                | b"JSON.MSET"
                | b"JSON.NUMINCRBY"
                | b"JSON.NUMMULTBY"
                | b"JSON.NUMPOWBY"
                | b"JSON.SET"
                | b"JSON.STRAPPEND"
                | b"JSON.TOGGLE"
                | b"LINSERT"
                | b"LMOVE"
                | b"LMOVEM"
                | b"LMPOP"
                | b"LPOP"
                | b"LPUSH"
                | b"LPUSHX"
                | b"LREM"
                | b"LSET"
                | b"LTRIM"
                | b"MIGRATE"
                | b"MOVE"
                | b"MSET"
                | b"MSETEX"
                | b"MSETNX"
                | b"PERSIST"
                | b"PEXPIRE"
                | b"PEXPIREAT"
                | b"PFADD"
                | b"PFCOUNT"
                | b"PFDEBUG"
                | b"PFMERGE"
                | b"PSETEX"
                | b"PUBLISH"
                | b"RENAME"
                | b"RENAMENX"
                | b"RESTORE"
                | b"RESTORE-ASKING"
                | b"RPOP"
                | b"RPOPLPUSH"
                | b"RPUSH"
                | b"RPUSHX"
                | b"SADD"
                | b"SADDEX"
                | b"SDIFFSTORE"
                | b"SET"
                | b"SETBIT"
                | b"SETEX"
                | b"SETNX"
                | b"SETRANGE"
                | b"SEXPIRE"
                | b"SEXPIREAT"
                | b"SINTERSTORE"
                | b"SMOVE"
                | b"SORT"
                | b"SPERSIST"
                | b"SPEXPIRE"
                | b"SPEXPIREAT"
                | b"SPOP"
                | b"SPUBLISH"
                | b"SREM"
                | b"SUNIONSTORE"
                | b"SWAPDB"
                | b"TDIGEST.ADD"
                | b"TDIGEST.CREATE"
                | b"TDIGEST.MERGE"
                | b"TDIGEST.RESET"
                | b"TOPK.ADD"
                | b"TOPK.INCRBY"
                | b"TOPK.RESERVE"
                | b"TRIMSLOTS"
                | b"TS.ADD"
                | b"TS.ALTER"
                | b"TS.CREATE"
                | b"TS.CREATERULE"
                | b"TS.DECRBY"
                | b"TS.DEL"
                | b"TS.DELETERULE"
                | b"TS.INCRBY"
                | b"TS.MADD"
                | b"UNLINK"
                | b"VADD"
                | b"VREM"
                | b"VSETATTR"
                | b"XACK"
                | b"XACKDEL"
                | b"XADD"
                | b"XAUTOCLAIM"
                | b"XCFGSET"
                | b"XCLAIM"
                | b"XDEL"
                | b"XDELEX"
                | b"XIDMPRECORD"
                | b"XNACK"
                | b"XREADGROUP"
                | b"XSETID"
                | b"XTRIM"
                | b"ZADD"
                | b"ZDIFFSTORE"
                | b"ZINCRBY"
                | b"ZINTERSTORE"
                | b"ZMOVE"
                | b"ZMOVEMEMBER"
                | b"ZMPOP"
                | b"ZPOPMAX"
                | b"ZPOPMIN"
                | b"ZRANGESTORE"
                | b"ZREM"
                | b"ZREMRANGEBYLEX"
                | b"ZREMRANGEBYRANK"
                | b"ZREMRANGEBYSCORE"
                | b"ZUNIONSTORE"
        ))
}
