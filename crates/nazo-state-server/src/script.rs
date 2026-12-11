//! Redis Lua command admission, transient script cache and atomic script execution.
mod compiled;
mod flags;
pub(crate) mod library;
#[cfg(feature = "cluster")]
pub(crate) mod route;
mod vm;
pub(crate) mod watch;
pub(crate) mod work;
use crate::{
    engine::Engine,
    pipeline::Staged,
    resp::{self, Args, bulk, error},
    resp_codec::RespVersion,
    session::Waiters,
    transaction::ScopeRows,
};
use nazo_state::{Codec, DatabaseId, DecimalI64};
use sha1::{Digest, Sha1};
use std::{
    collections::{HashMap, VecDeque},
    io,
    sync::{Arc, Mutex, OnceLock},
    time::Instant,
};

use flags::Flags;
use library::VmCatalog;
#[cfg(feature = "cluster")]
thread_local! {
    static ROUTING: std::cell::Cell<(bool, bool)> = const { std::cell::Cell::new((false, false)) };
}
#[cfg(feature = "cluster")]
pub(crate) struct Routing((bool, bool));
#[cfg(feature = "cluster")]
impl Routing {
    pub(crate) fn enter(asking: bool, readonly: bool) -> Self {
        Self(ROUTING.replace((asking, readonly)))
    }
}
#[cfg(feature = "cluster")]
impl Drop for Routing {
    fn drop(&mut self) {
        ROUTING.set(self.0);
    }
}
#[derive(Clone, Copy, Default)]
pub(super) struct Admission {
    pub(super) oom: bool,
    #[cfg(feature = "replication")]
    pub(super) replica: bool,
    #[cfg(feature = "replication")]
    pub(super) stale: bool,
    #[cfg(feature = "cluster")]
    pub(super) asking: bool,
    #[cfg(feature = "cluster")]
    pub(super) cluster_readonly: bool,
}
impl Admission {
    pub(super) fn capture(_waiters: &Waiters) -> Self {
        #[cfg(feature = "cluster")]
        let (asking, cluster_readonly) = ROUTING.get();
        Self {
            oom: crate::memory_controls::pre_command_oom(),
            #[cfg(feature = "replication")]
            replica: _waiters.follower.active() && !crate::replay::replaying(),
            #[cfg(feature = "replication")]
            stale: _waiters.follower.stale() && !crate::replay::replaying(),
            #[cfg(feature = "cluster")]
            asking,
            #[cfg(feature = "cluster")]
            cluster_readonly,
        }
    }
}
#[derive(Clone, Copy)]
pub(super) struct Context<'scope, 'catalog> {
    pub(super) database: DatabaseId,
    pub(super) databases: crate::database::DatabaseLimit,
    pub(super) cluster: bool,
    pub(super) search: &'scope crate::search::Scope<'catalog>,
    pub(super) waiters: &'scope Waiters,
    #[cfg(feature = "cluster")]
    pub(super) routing: Option<&'scope watch::Scope>,
    pub(super) admission: Admission,
}
#[derive(Default)]
pub(super) struct Scripts {
    pub(crate) executor: work::Executor,
    // Source admission and its LRU remain authoritative. Encoded programs are
    // optional derivatives, never persistence data or a retained VM graph.
    cache: Mutex<Cache>,
    compiled_retention: OnceLock<Arc<compiled::Retention>>,
    lua_config: Arc<nazo_lua_libraries::Config>,
    functions: VmCatalog,
    active: Mutex<Vec<(bool, std::sync::Weak<Running>)>>,
    watches: Mutex<Option<Arc<watch::Scope>>>,
}
#[derive(Default)]
struct Cache {
    source: HashMap<String, Arc<[u8]>>,
    lru: VecDeque<String>,
    // This indirection is intentional: an unused Scripts keeps only a nullable
    // map owner. Admission pays for the boxed map and its entries.
    #[allow(
        clippy::box_collection,
        reason = "Keep the optional encoded cache pointer-sized until first image admission"
    )]
    images: Option<Box<HashMap<String, Arc<compiled::Image>>>>,
}
struct CachedSource {
    hash: String,
    source: Arc<[u8]>,
    image: Option<Arc<compiled::Image>>,
}
// A kill and the first write must agree on one order. Scripts with earlier
// writes retain those effects on ordinary Lua errors (as in Redis).
pub(super) struct Running(std::sync::atomic::AtomicU8, Mutex<RunDetails>);
struct RunDetails {
    started: Instant,
    load_deadline: Option<Instant>,
    admission: Option<crate::client::pause::ScriptHandle>,
    name: String,
    command: Vec<Vec<u8>>,
    counts: (usize, usize),
}
impl Default for Running {
    fn default() -> Self {
        Self(
            std::sync::atomic::AtomicU8::new(0),
            Mutex::new(RunDetails {
                started: Instant::now(),
                load_deadline: None,
                admission: None,
                name: String::new(),
                command: Vec::new(),
                counts: (0, 0),
            }),
        )
    }
}
impl Running {
    fn wrote(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire) == 1
    }
    fn check(&self) -> omnilua::Result<()> {
        if self.0.load(std::sync::atomic::Ordering::Acquire) == 2 {
            Err(vm::lua_error("Script killed by user with SCRIPT KILL..."))
        } else {
            let details = self.1.lock().unwrap();
            if details.load_deadline.is_some_and(|at| Instant::now() >= at) {
                return Err(vm::lua_error("FUNCTION LOAD timeout"));
            }
            if let Some(admission) = &details.admission {
                admission.poll();
            }
            Ok(())
        }
    }
    fn write(&self) -> omnilua::Result<()> {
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
    fn begin_load(&self) {
        self.0.store(0, std::sync::atomic::Ordering::Release);
        let mut details = self.1.lock().unwrap();
        details.admission = None;
        details.started = Instant::now();
        details.load_deadline = details
            .started
            .checked_add(std::time::Duration::from_millis(500));
    }
    fn finish_load(&self) {
        self.1.lock().unwrap().load_deadline = None;
        self.0.store(3, std::sync::atomic::Ordering::Release);
    }
}
impl Scripts {
    pub(crate) fn shutdown(&self) {
        for (_, weak) in self.active.lock().unwrap().iter() {
            if let Some(running) = weak.upgrade() {
                let _ = running.0.try_update(
                    std::sync::atomic::Ordering::AcqRel,
                    std::sync::atomic::Ordering::Acquire,
                    |phase| (phase < 2).then_some(2),
                );
            }
        }
    }
    pub(crate) fn watch_scope(&self) -> Option<Arc<watch::Scope>> {
        self.watches.lock().unwrap().clone()
    }
    pub(crate) fn reload_functions(&self) {
        self.functions.reset();
    }
    fn track(
        &self,
        running: &Arc<Running>,
        function: bool,
        a: Args<'_>,
        name: &str,
        admission: crate::client::pause::ScriptHandle,
    ) {
        let mut list = self.active.lock().unwrap();
        list.retain(|(_, w)| {
            w.upgrade().is_some_and(|r| {
                !Arc::ptr_eq(&r, running) && r.0.load(std::sync::atomic::Ordering::Acquire) != 3
            })
        });
        running.0.store(0, std::sync::atomic::Ordering::Release);
        *running.1.lock().unwrap() = RunDetails {
            started: Instant::now(),
            load_deadline: None,
            admission: Some(admission),
            name: name.to_owned(),
            command: if function {
                a.tail(0).map(<[u8]>::to_vec).collect()
            } else {
                Vec::new()
            },
            counts: if function {
                self.functions.counts()
            } else {
                (0, 0)
            },
        };
        list.push((function, Arc::downgrade(running)));
    }
    fn running_stats(&self, v: RespVersion, out: &mut Vec<u8>) -> bool {
        let list = self.active.lock().unwrap();
        for (function, weak) in list.iter() {
            let Some(running) = weak.upgrade() else {
                continue;
            };
            if running.0.load(std::sync::atomic::Ordering::Acquire) == 3 {
                continue;
            }
            if !function {
                error(out, crate::client::pause::EVAL_BUSY_ERROR);
                return true;
            }
            let details = running.1.lock().unwrap();
            library::header(out, v, 2);
            bulk(out, Some(b"running_script"));
            library::header(out, v, 3);
            bulk(out, Some(b"name"));
            bulk(out, Some(details.name.as_bytes()));
            bulk(out, Some(b"command"));
            out.extend_from_slice(resp::numeric_line(
                &mut [0; 24],
                b'*',
                details.command.len() as i64,
            ));
            for arg in &details.command {
                bulk(out, Some(arg));
            }
            bulk(out, Some(b"duration_ms"));
            resp::int(out, details.started.elapsed().as_millis() as i64);
            library::engines(out, v, details.counts);
            return true;
        }
        false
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
                if let Some(images) = &mut cache.images {
                    images.remove(&old);
                }
            }
        }
    }
    fn lookup(&self, raw: &[u8]) -> Option<CachedSource> {
        let hash = std::str::from_utf8(raw).ok()?.to_ascii_lowercase();
        let mut c = self.cache.lock().unwrap();
        if let Some(i) = c.lru.iter().position(|v| v == &hash) {
            let h = c.lru.remove(i)?;
            c.lru.push_back(h);
        }
        Some(CachedSource {
            source: c.source.get(&hash)?.clone(),
            image: c
                .images
                .as_ref()
                .and_then(|images| images.get(&hash).cloned()),
            hash,
        })
    }
    fn image_for_source(&self, hash: &str, code: &[u8]) -> (bool, Option<Arc<compiled::Image>>) {
        let cache = self.cache.lock().unwrap();
        let exact = cache
            .source
            .get(hash)
            .is_some_and(|source| source.as_ref() == code);
        let image = exact
            .then(|| cache.images.as_ref()?.get(hash).cloned())
            .flatten();
        (exact, image)
    }
    fn image_limit(&self) -> usize {
        self.compiled_retention
            .get()
            .map_or(compiled::MAX_IMAGE_BYTES, |owner| owner.available())
    }
    fn remember_image(&self, hash: &str, source: &[u8], bytes: Vec<u8>) {
        let mut cache = self.cache.lock().unwrap();
        if !cache
            .source
            .get(hash)
            .is_some_and(|cached| cached.as_ref() == source)
            || cache
                .images
                .as_ref()
                .is_some_and(|images| images.contains_key(hash))
        {
            return;
        }
        let owner = self.compiled_retention.get_or_init(Arc::default);
        if let Some(image) = owner.retain(bytes) {
            cache
                .images
                .get_or_insert_with(Default::default)
                .insert(hash.to_owned(), image);
        }
    }
    fn forget_image(&self, hash: &str, failed: &Arc<compiled::Image>) {
        let mut cache = self.cache.lock().unwrap();
        if let Some(images) = &mut cache.images
            && images
                .get(hash)
                .is_some_and(|image| Arc::ptr_eq(image, failed))
        {
            images.remove(hash);
        }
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
pub(crate) fn entry(verb: &[u8]) -> bool {
    matches!(verb.first().map(u8::to_ascii_uppercase), Some(b'E' | b'F'))
        && [
            b"EVAL".as_slice(),
            b"EVALSHA",
            b"EVAL_RO",
            b"EVALSHA_RO",
            b"FCALL",
            b"FCALL_RO",
        ]
        .iter()
        .any(|name| verb.eq_ignore_ascii_case(name))
}
pub(super) fn barrier(args: Args<'_>) -> bool {
    let verb = args.at(0);
    if !matches!(verb.first().map(u8::to_ascii_uppercase), Some(b'E' | b'F')) {
        return false;
    }
    [
        b"EVAL".as_slice(),
        b"EVALSHA",
        b"EVAL_RO",
        b"EVALSHA_RO",
        b"FCALL",
        b"FCALL_RO",
    ]
    .iter()
    .any(|name| verb.eq_ignore_ascii_case(name))
        || verb.eq_ignore_ascii_case(b"FUNCTION")
            && args.get(1).is_some_and(|sub| {
                sub.eq_ignore_ascii_case(b"LOAD") || sub.eq_ignore_ascii_case(b"RESTORE")
            })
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
fn compile_message(e: &vm::Error) -> String {
    e.message.clone()
}
fn runtime_message(e: &vm::Error, name: &str) -> String {
    let source = if e.message.contains("user_function:") || e.trace.contains("user_function:") {
        "user_function"
    } else {
        "user_script"
    };
    let marker = format!("{source}:");
    let trace = format!("{}\n{}", e.message, e.trace);
    let line = trace
        .match_indices(&marker)
        .find_map(|(pos, _)| {
            let start = pos + marker.len();
            let digits = trace[start..]
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
            (digits > 0).then(|| &trace[start..start + digits])
        })
        .unwrap_or("1");
    let first = e.message.lines().next().unwrap_or(&e.message);
    let body = first;
    if body.starts_with("Script attempted to access nonexistent global variable") {
        format!("{source}:{line}: {body} script: {name}, on @{source}:{line}.")
    } else {
        format!("{body} script: {name}, on @{source}:{line}.")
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
    if crate::commands::builtin_help(a, out) {
        return;
    }
    let sub = a.get(1).unwrap_or_default();
    if sub.eq_ignore_ascii_case(b"LOAD") && a.len() == 3 {
        let source = a.at(2);
        let hash = digest(source);
        let body = match Flags::header(source) {
            Ok((body, _)) => body,
            Err(message) => {
                err_text(out, "-ERR ", &message);
                return;
            }
        };
        match vm::Vm::new(cache.functions.bootstrap()).and_then(|vm| vm.compile(body)) {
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
        cache.lua_config.reset();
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
enum Program {
    Eval(vm::Vm, vm::Function),
    Library(Arc<library::Library>, usize),
}
pub(super) struct Prepared {
    program: Program,
    read_only: bool,
    readonly_command: bool,
    flags: Flags,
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
            return Some(Self {
                program: Program::Library(definition, index),
                read_only: ro || flags.readonly(),
                readonly_command: ro,
                flags,
                name: String::from_utf8_lossy(a.at(1)).into_owned(),
            });
        }
        let from_cache = verb.starts_with(b"EVALSHA");
        let mut stored = if from_cache {
            let Some(source) = cache.lookup(a.at(1)) else {
                error(out, "-NOSCRIPT No matching script. Please use EVAL.");
                return None;
            };
            Some(source)
        } else {
            None
        };
        let stored_image = stored.as_mut().and_then(|cached| cached.image.take());
        let code = stored.as_ref().map_or(a.at(1), |cached| &cached.source[..]);
        let (body, flags) = match Flags::header(code) {
            Ok(value) => value,
            Err(message) => {
                err_text(out, "-ERR ", &message);
                return None;
            }
        };
        let name = digest(code);
        let (image_key, repeated, image) = if let Some(cached) = &stored {
            (cached.hash.as_str(), true, stored_image)
        } else {
            let (repeated, image) = cache.image_for_source(&name, code);
            (name.as_str(), repeated, image)
        };
        let create = || {
            vm::Vm::with_config(
                cache.lua_config.clone(),
                cache.functions.random(),
                cache.functions.bootstrap(),
            )
        };
        let result = create().and_then(|mut vm| {
            if let Some(image) = &image {
                match vm.compile_image(image.bytes()) {
                    Ok(func) => return Ok((vm, func, true)),
                    Err(_) => {
                        // An import may have a different temporary quota peak.
                        // Never retry in its partially initialized VM.
                        drop(vm);
                        cache.forget_image(image_key, image);
                        vm = create()?;
                    }
                }
            }
            let func = vm.compile(body)?;
            Ok((vm, func, false))
        });
        match result {
            Ok((vm, func, imported)) => {
                if !from_cache {
                    cache.remember(&name, code, false);
                }
                if repeated && !imported {
                    let maximum = cache.image_limit();
                    if maximum != 0
                        && let Some((bytes, reservation)) = vm.export_image(func, maximum)
                    {
                        // Keep the producer's temporary heap charge until the
                        // Vec is admitted or dropped. Retained bytes then have
                        // the independent, service-wide live-image bound.
                        cache.remember_image(image_key, code, bytes);
                        drop(reservation);
                    }
                }
                Some(Self {
                    program: Program::Eval(vm, func),
                    read_only: ro || flags.readonly(),
                    readonly_command: ro,
                    flags,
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
        waiters: &Waiters,
        db: &impl Engine,
        (a, n): (Args<'_>, usize),
        context: Option<Context<'_, '_>>,
        ver: RespVersion,
        out: &mut Vec<u8>,
    ) -> Option<Vec<u8>> {
        let admission =
            context.map_or_else(|| Admission::capture(waiters), |context| context.admission);
        if let Err(message) = self.flags.admit(
            self.readonly_command,
            context.is_some_and(|context| context.cluster),
            #[cfg(feature = "replication")]
            admission.replica,
            #[cfg(feature = "replication")]
            admission.stale,
            admission.oom,
        ) {
            let start = out.len();
            error(out, message);
            crate::diagnostics::rejected(a, &out[start..]);
            return None;
        }
        let keys = a.tail(3).take(n).collect::<Vec<_>>();
        let argv = a.tail(3 + n).collect::<Vec<_>>();
        let missing = std::cell::RefCell::new(None);
        let function = matches!(self.program, Program::Library(..));
        let invoke = |vm: &vm::Vm, func: &vm::Function| {
            let (handle, running) = waiters.clients.begin_script(
                function,
                waiters
                    .config
                    .lua_time_limit
                    .load(std::sync::atomic::Ordering::Relaxed),
            );
            waiters
                .scripts
                .track(&vm.running, function, a, &self.name, handle);
            let result = vm.invoke(
                func,
                (&keys, &argv),
                db,
                vm::Mode {
                    readonly: self.read_only,
                    flags: self.flags,
                    admission,
                    client: ver,
                    function,
                    context,
                },
                &missing,
            );
            drop(running);
            let stopped = vm.running.0.swap(3, std::sync::atomic::Ordering::AcqRel);
            if stopped == 2 {
                match result {
                    Err(error)
                        if error
                            .message
                            .contains("Script killed by user with SCRIPT KILL") =>
                    {
                        Err(error)
                    }
                    _ => Err(vm::Error::runtime(
                        "Script killed by user with SCRIPT KILL...",
                    )),
                }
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
            Err(e) => {
                let message = runtime_message(&e, &self.name);
                let start = out.len();
                err_text(out, if e.reply { "-" } else { "-ERR " }, &message);
                crate::diagnostics::reply_error(&out[start..], e.ignore_error_stats);
            }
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
        if E::ATOMIC_COMMANDS
            && a.get(1)
                .is_some_and(|sub| sub.eq_ignore_ascii_case(b"FLUSH"))
        {
            // Settings belong to the EVAL engine. Reset them at the same
            // publication boundary as complete scripts, including those that
            // run inside EXEC. KILL stays outside this scope so it can interrupt.
            db.command_scope(|_| {
                script_command(&waiters.scripts, a, out);
                Ok((Vec::new(), ()))
            })?;
        } else {
            script_command(&waiters.scripts, a, out);
        }
        return Ok(true);
    }
    if verb.eq_ignore_ascii_case(b"FUNCTION") {
        if a.get(1).is_some_and(|s| s.eq_ignore_ascii_case(b"KILL")) && a.len() == 2 {
            waiters.scripts.kill(true, out);
        } else if a.len() == 2
            && a.at(1).eq_ignore_ascii_case(b"STATS")
            && waiters.scripts.running_stats(ver, out)
        {
        } else if library::command(db, &waiters.scripts.functions, a, ver, out)? {
            #[cfg(feature = "replication")]
            waiters.primary.function(a);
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
    crate::diagnostics::monitor_event(a, Some(id.0), false, true);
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
    let admission = Admission::capture(waiters);
    let mut reply = Vec::new();
    let publications = crate::pubsub::Pending::new(waiters);
    let search = waiters.search.scope(waiters.search_distributed());
    let watched = watch::Guard::new(&waiters.scripts, db)?;
    let _tracking = crate::client::tracking::atomic();
    let _capture = nazo_state::AccessSnapshot::enter();
    let scope_result = db.command_scope(|read| {
        let mut rows = ScopeRows::new(read).with_watches(watched.scope.clone());
        let staged = Staged::new(&[], &mut rows)
            .with_publications(&publications)
            .with_lazy_expiry(db.lazy_expiry_enabled())
            .with_array_config(db.array_config())
            .with_index_state(db)
            .with_memory_view(db.memory_view())
            .with_stream_config(db.stream_config())
            .with_bitmap_roaring(db.bitmap_roaring())
            .with_bitmap_max_bytes(db.bitmap_max_bytes())
            .with_cluster_mode(waiters.cluster_mode())
            .with_script_mode(true);
        // Resolve the function catalog while the same keyspace scope is held.
        // A concurrent FUNCTION REPLACE cannot change the selected definition
        // between lookup and invocation.
        let definition = if is_function {
            let found = library::find(&staged, &waiters.scripts.functions, a.at(1))?;
            if found.is_none() {
                error(&mut reply, "-ERR Function not found");
                return Ok((Vec::new(), Vec::new()));
            }
            found
        } else {
            None
        };
        if let Some(program) = Prepared::new(&waiters.scripts, a, definition, &mut reply) {
            let context = Context {
                database: id,
                databases: waiters.databases,
                cluster: waiters.cluster_mode(),
                search: &search,
                waiters,
                #[cfg(feature = "cluster")]
                routing: waiters.cluster.as_ref().map(|_| watched.scope.as_ref()),
                admission,
            };
            program.run(waiters, &staged, (a, n), Some(context), ver, &mut reply);
        }
        search.finish(&staged)?;
        Ok(rows.finish())
    });
    watched.publish(db, scope_result.is_ok())?;
    let wakes = scope_result?;
    publications.commit()?;
    for key in wakes {
        waiters.lists.pushed_physical(&key);
    }
    out.extend(reply);
    Ok(true)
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
        } else if library::command(db, &cache.functions, a, v, out)? {
            #[cfg(feature = "replication")]
            db.replicate_function(a);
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
    waiters: &Waiters,
    v: RespVersion,
    prepared: Option<Prepared>,
    context: Option<Context<'_, '_>>,
    out: &mut Vec<u8>,
) -> Option<Vec<u8>> {
    let cache = &waiters.scripts;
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
    program.run(waiters, db, (a, n), context, v, out)
}

#[cfg(test)]
mod barrier_tests {
    use super::*;

    fn classify(parts: &[&[u8]]) -> bool {
        let mut bytes = Vec::new();
        let mut spans = Vec::new();
        for part in parts {
            let start = bytes.len();
            bytes.extend_from_slice(part);
            spans.push((start, bytes.len()));
        }
        barrier(Args::from_spans(&bytes, &spans))
    }

    #[test]
    fn script_barriers_precede_arity_validation() {
        for name in [
            b"EVAL".as_slice(),
            b"EVALSHA",
            b"EVAL_RO",
            b"EVALSHA_RO",
            b"FCALL",
            b"FCALL_RO",
        ] {
            assert!(classify(&[name]));
            assert!(classify(&[&name.to_ascii_lowercase(), b"invalid"]));
        }
        assert!(classify(&[b"FUNCTION", b"LOAD"]));
        assert!(classify(&[b"fUnCtIoN", b"rEsToRe"]));
        for command in [
            b"".as_slice(),
            b"EVALX",
            b"FCAL",
            b"\xffEVAL",
            b"FUNCTION",
            b"SCRIPT",
            b"GET",
        ] {
            assert!(!classify(&[command]));
        }
        assert!(!classify(&[b"FUNCTION", b"KILL"]));
        assert!(!classify(&[b"SCRIPT", b"LOAD"]));
    }
}
