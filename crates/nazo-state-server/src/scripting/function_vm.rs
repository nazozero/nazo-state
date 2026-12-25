//! Function registration and execution on the owning thread.
use super::vm::{
    MAX_ARGUMENTS, MAX_BYTES, MAX_SOURCE, Policy, bootstrap_interrupt, invalid, run_with_hooks,
};
use crate::resp_codec::RespVersion;
use omnilua::{Function, Lua, Sandbox, Table, Value, Variadic};
use std::collections::BTreeMap;

mod catalog;
use catalog::stage;
pub(super) use catalog::{Mutation, RestorePolicy};

const MAX_FUNCTIONS: usize = 128;
const REGISTRATION: &str = "nazo-private-lua-function-registration";

pub(super) struct LibraryVm {
    name: Vec<u8>,
    source: Vec<u8>,
    functions: BTreeMap<Vec<u8>, Registered>,
    sandbox: Sandbox,
    interrupt: super::vm::HookSlot,
    json_budget: super::cjson::JsonBudget,
    msgpack_budget: super::msgpack::Budget,
    string_budget: super::strings::Budget,
    hook_slot: Table,
    lua: Lua,
}

struct Registered {
    name: Vec<u8>,
    callback: Function,
    description: Option<Vec<u8>>,
    policy: Policy,
}

fn valid_name(name: &[u8]) -> bool {
    !name.is_empty() && name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

impl Registered {
    fn parse(args: &[Value]) -> omnilua::Result<Self> {
        let [Value::Table(options)] = args else {
            let [Value::String(name), Value::Function(callback)] = args else {
                return Err(invalid(
                    "expected a name and a callback or a registration table",
                ));
            };
            return Ok(Self {
                name: name.as_bytes()?,
                callback: callback.clone(),
                description: None,
                policy: Policy {
                    declared: true,
                    ..Policy::default()
                },
            });
        };
        let (mut name, mut callback, mut description, mut flags) = (None, None, None, None);
        for (key, value) in options.raw_pairs()? {
            let Value::String(key) = key else {
                return Err(invalid("named function argument key must be a string"));
            };
            match (key.as_bytes()?.to_ascii_lowercase().as_slice(), value) {
                (b"function_name", Value::String(value)) if name.is_none() => {
                    name = Some(value.as_bytes()?)
                }
                (b"callback", Value::Function(value)) if callback.is_none() => {
                    callback = Some(value)
                }
                (b"description", Value::String(value)) if description.is_none() => {
                    description = Some(value.as_bytes()?)
                }
                (b"flags", Value::Table(values)) if flags.is_none() => {
                    let mut policy = Policy {
                        declared: true,
                        ..Policy::default()
                    };
                    for index in 1.. {
                        let flag = match values.raw_get::<_, Value>(index)? {
                            Value::Nil => break,
                            Value::String(flag) => flag.as_bytes()?,
                            _ => return Err(invalid("unknown or unsupported function flag")),
                        };
                        if !policy.set_flag(&flag.to_ascii_lowercase()) {
                            return Err(invalid("unknown or unsupported function flag"));
                        }
                    }
                    flags = Some(policy);
                }
                _ => return Err(invalid("unknown, duplicate or invalid function argument")),
            }
        }
        let policy = flags.unwrap_or(Policy {
            declared: true,
            ..Policy::default()
        });
        Ok(Self {
            name: name.ok_or_else(|| invalid("function name is required"))?,
            callback: callback.ok_or_else(|| invalid("function callback is required"))?,
            description,
            policy,
        })
    }
}

impl LibraryVm {
    pub(super) fn load(source: &[u8]) -> omnilua::Result<Self> {
        if source.len() > MAX_SOURCE {
            return Err(invalid("function library source exceeds byte limit"));
        }
        let Some(line_end) = source.iter().position(|&b| b == b'\n') else {
            return Err(invalid("missing library metadata"));
        };
        let (shebang, body) = source.split_at(line_end);
        let name = shebang
            .strip_prefix(b"#!lua name=")
            .filter(|name| valid_name(name))
            .ok_or_else(|| invalid("invalid library metadata"))?;
        if body[1..].starts_with(b"\x1b") {
            return Err(invalid("invalid library source"));
        }

        let (lua, sandbox, interrupt) = bootstrap_interrupt()?;
        let string_budget = super::strings::Budget::new();
        super::logging::prepare(&lua, &string_budget)?;
        let mut functions = BTreeMap::new();
        let redis = lua.create_table()?;
        super::vm::version_fields(&redis)?;
        super::logging::expose(&lua, &redis)?;
        let registration_meta = lua.create_table()?;
        registration_meta.raw_set(
            "__index",
            lua.create_function(
                |_, (_table, key): (Value, omnilua::LuaString)| -> omnilua::Result<Value> {
                    Err(invalid(&format!(
                        "function registration cannot access '{}'",
                        String::from_utf8_lossy(&key.as_bytes()?)
                    )))
                },
            )?,
        )?;
        registration_meta.raw_set("__metatable", false)?;
        redis.set_metatable(Some(&registration_meta))?;
        // Registration has a smaller global surface than function execution.
        // Each registered callback keeps the compiled chunk's environment;
        // switch that environment to the normal, already sandboxed globals
        // only after every registration has succeeded.
        let env = lua.create_table()?;
        let globals = lua.globals();
        let meta = lua.create_table()?;
        let loading = std::rc::Rc::new(std::cell::Cell::new(true));
        lua.set_named_registry_value(REGISTRATION, redis.clone())?;
        let index_loading = loading.clone();
        meta.raw_set(
            "__index",
            lua.create_function(
                move |lua, (_table, key): (Value, omnilua::LuaString)| -> omnilua::Result<Value> {
                    if index_loading.get() {
                        let bytes = key.as_bytes()?;
                        if bytes == b"redis" {
                            return lua.named_registry_value(REGISTRATION);
                        }
                        return Err(invalid(&format!(
                            "Script attempted to access nonexistent global variable '{}'",
                            String::from_utf8_lossy(&bytes)
                        )));
                    }
                    lua.globals().raw_get(key)
                },
            )?,
        )?;
        meta.raw_set(
            "__newindex",
            lua.create_function(|_, _: Variadic<Value>| -> omnilua::Result<()> {
                Err(invalid("Attempt to modify a readonly table"))
            })?,
        )?;
        meta.raw_set("__metatable", false)?;
        env.set_metatable(Some(&meta))?;
        let result = lua.scope(|scope| {
            let register = scope.create_function_mut(&lua, |_, args: Variadic<Value>| {
                let function = Registered::parse(&args.into_vec())?;
                if !valid_name(&function.name) {
                    return Err(invalid("invalid function name"));
                }
                let folded = function.name.to_ascii_lowercase();
                if functions.contains_key(&folded) || functions.len() == MAX_FUNCTIONS {
                    return Err(invalid("duplicate function name or registration limit"));
                }
                functions.insert(folded, function);
                Ok(())
            })?;
            redis.raw_set("register_function", register)?;
            lua.load(body)
                .set_name("@user_function")
                .set_environment(env)
                .exec()
        });
        redis.raw_set("register_function", Value::Nil)?;
        lua.unset_named_registry_value(REGISTRATION)?;
        result?;
        loading.set(false);
        if functions.is_empty() {
            return Err(invalid("no functions registered"));
        }
        super::bit::install(&lua)?;
        let json_budget = super::cjson::install(&lua)?;
        let msgpack_budget = super::msgpack::install(&lua)?;
        super::strings::install_existing(&lua, &string_budget)?;
        super::tables::install(&lua, &string_budget)?;
        super::utf8::install(&lua, &string_budget)?;
        super::packing::install(&lua, &string_budget)?;
        super::patterns::install(&lua, &string_budget)?;
        // Preserve the non-dumpable host-function contract of Redis callbacks.
        let private = lua.create_table()?;
        super::loaders::install(&lua, &string_budget, Some(private.clone()))?;
        super::coroutines::install(&lua)?;
        super::os_clock::install(&lua)?;
        super::lua_struct::install(&lua, &string_budget)?;
        let redis = lua.create_table()?;
        super::vm::version_fields(&redis)?;
        super::logging::expose(&lua, &redis)?;
        // Stable functions can be retained by a registered callback. Keep only
        // the current host hooks in a private slot. Forward varargs inside
        // the VM rather than round-tripping through a second native callback.
        let hook_slot = lua.create_table()?;
        static TRAMPOLINE: super::vm::StaticChunk = super::vm::StaticChunk::new(
            b"return function(slot,name) return function(...) return slot[1][name](...) end end",
        );
        let make = TRAMPOLINE.factory(&lua)?;
        for name in [
            "call",
            "pcall",
            "acl_check_cmd",
            "breakpoint",
            "debug",
            "setresp",
            "sha1hex",
            "status_reply",
            "error_reply",
        ] {
            let trampoline: Function = make.call((hook_slot.clone(), name))?;
            private.raw_set(trampoline.clone(), true)?;
            redis.raw_set(name, trampoline)?;
        }
        globals.raw_set("redis", redis)?;
        Ok(Self {
            name: name.to_vec(),
            source: source.to_vec(),
            functions,
            sandbox,
            interrupt,
            json_budget,
            msgpack_budget,
            string_budget,
            hook_slot,
            lua,
        })
    }

    pub(super) fn name(&self) -> &[u8] {
        &self.name
    }

    #[cfg(test)]
    pub(super) fn invoke(
        &self,
        name: &[u8],
        keys: &[&[u8]],
        args: &[&[u8]],
    ) -> omnilua::Result<Value> {
        self.invoke_controlled(
            None,
            name,
            keys,
            args,
            |_, _, _| Err(invalid("Redis command requires an invocation host")),
            |_| Err(invalid("ACL check requires an invocation host")),
            |value, _| Ok(value),
        )
    }

    #[cfg(test)]
    fn invoke_scoped<T>(
        &self,
        name: &[u8],
        keys: &[&[u8]],
        args: &[&[u8]],
        call: impl FnMut(&Lua, Vec<Vec<u8>>, RespVersion) -> omnilua::Result<Value>,
        acl: impl Fn(Vec<Vec<u8>>) -> omnilua::Result<bool>,
        finish: impl FnOnce(Value, RespVersion) -> omnilua::Result<T>,
    ) -> omnilua::Result<T> {
        self.invoke_controlled(None, name, keys, args, call, acl, finish)
    }

    #[allow(clippy::too_many_arguments)]
    fn invoke_controlled<T>(
        &self,
        turn: Option<std::sync::Arc<super::interrupt::Turn>>,
        name: &[u8],
        keys: &[&[u8]],
        args: &[&[u8]],
        call: impl FnMut(&Lua, Vec<Vec<u8>>, RespVersion) -> omnilua::Result<Value>,
        acl: impl Fn(Vec<Vec<u8>>) -> omnilua::Result<bool>,
        finish: impl FnOnce(Value, RespVersion) -> omnilua::Result<T>,
    ) -> omnilua::Result<T> {
        let callback = &self
            .functions
            .get(name)
            .ok_or_else(|| invalid("Function not found"))?
            .callback;
        if keys.len().saturating_add(args.len()) > MAX_ARGUMENTS
            || keys
                .iter()
                .chain(args)
                .try_fold(0usize, |sum, arg| {
                    sum.checked_add(arg.len()).filter(|size| *size <= MAX_BYTES)
                })
                .is_none()
        {
            return Err(invalid("function argument budget exceeded"));
        }
        self.sandbox.reset();
        self.json_budget.reset();
        self.msgpack_budget.reset();
        self.string_budget.reset();
        let table = |values: &[&[u8]]| -> omnilua::Result<Table> {
            let table = self.lua.create_table()?;
            for (index, value) in values.iter().enumerate() {
                table.raw_set(index + 1, self.lua.create_string(value)?)?;
            }
            Ok(table)
        };
        let hooks = self.lua.create_table()?;
        self.hook_slot.raw_set(1, hooks.clone())?;
        self.interrupt.replace(turn);
        let result = run_with_hooks(
            &self.lua,
            hooks,
            call,
            acl,
            |_| {
                let arguments = (table(keys)?, table(args)?);
                self.lua.set_capture_tracebacks(true);
                let result = callback.call(arguments);
                self.lua.set_capture_tracebacks(false);
                result
            },
            finish,
        );
        self.interrupt.replace(None);
        self.hook_slot.raw_set(1, Value::Nil)?;
        result
    }
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/function_vm.rs"]
mod tests;

/// Dedicated owner keeps non-Send interpreter handles on their creation thread.
/// This is internal; the caller owns the nested Redis transaction.
pub(crate) struct Worker {
    queue: std::sync::mpsc::SyncSender<Job>,
    admitted: std::sync::Mutex<()>,
}
pub(crate) struct Invocation<'a> {
    worker: &'a Worker,
    _admission: std::sync::MutexGuard<'a, ()>,
}

pub(super) struct Prepared {
    pub(super) name: Vec<u8>,
    pub(super) raw: Vec<u8>,
}

/// The reservation must outlive all provisional edits and their commit decision.
pub(crate) struct CatalogExec<'a> {
    worker: &'a Worker,
    finished: bool,
    changed: bool,
}
type PreparedReply = std::sync::mpsc::SyncSender<Result<Prepared, String>>;
type NestedReply = Result<super::replies::FunctionReply, &'static str>;

enum Event {
    CheckAcl {
        args: Vec<Vec<u8>>,
        reply: std::sync::mpsc::SyncSender<Result<bool, &'static str>>,
    },
    Nested {
        args: Vec<Vec<u8>>,
        version: RespVersion,
        read_only: bool,
        reply: std::sync::mpsc::SyncSender<NestedReply>,
    },
    Done(Result<Vec<u8>, String>),
}

enum Job {
    Mutate {
        mutation: Mutation,
        reply: PreparedReply,
        commit: std::sync::mpsc::Receiver<bool>,
        published: std::sync::mpsc::SyncSender<()>,
    },
    BeginCatalogExec(std::sync::mpsc::SyncSender<std::io::Result<()>>),
    StageCatalogExec(Mutation, PreparedReply),
    FinishCatalogExec {
        commit: bool,
        reply: std::sync::mpsc::SyncSender<()>,
    },
    List {
        pattern: Option<Vec<u8>>,
        code: bool,
        version: RespVersion,
        reply: std::sync::mpsc::SyncSender<Vec<u8>>,
    },
    Policy(Vec<u8>, std::sync::mpsc::SyncSender<Option<Policy>>),
    Counts(std::sync::mpsc::SyncSender<(usize, usize)>),
    Dump(std::sync::mpsc::SyncSender<std::io::Result<Vec<u8>>>),
    Call {
        version: RespVersion,
        turn: std::sync::Arc<super::interrupt::Turn>,
        events: std::sync::mpsc::SyncSender<Event>,
    },
}

impl Worker {
    pub(super) fn start() -> std::io::Result<Self> {
        let (queue, jobs) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("nazo-lua-functions".into())
            .spawn(move || {
                let mut libraries = BTreeMap::new();
                let mut json_config = super::cjson::Config::default();
                let mut transaction = None::<(catalog::Undo, super::cjson::Config, bool)>;
                while let Ok(job) = jobs.recv() {
                    match job {
                        Job::Mutate {
                            mutation,
                            reply,
                            commit,
                            published,
                        } => {
                            let resets_precision = matches!(&mutation, Mutation::Flush { .. });
                            match stage(&libraries, mutation) {
                            Ok((plan, prepared)) => {
                                if reply.send(Ok(prepared)).is_ok() && commit.recv() == Ok(true) {
                                    if resets_precision {
                                        json_config = super::cjson::Config::default();
                                    }
                                    plan.apply(&mut libraries, published);
                                }
                            }
                            Err(error) => {
                                let _ = reply.send(Err(error.to_string()));
                            }
                            }
                        }
                        Job::BeginCatalogExec(reply) => {
                            let result = if transaction.is_some() {
                                Err(std::io::Error::other("Lua catalog transaction already active"))
                            } else {
                                json_config.snapshot().map(|snapshot| {
                                    let original = std::mem::replace(&mut json_config, snapshot);
                                    transaction = Some((catalog::Undo::default(), original, true));
                                })
                            };
                            if reply.send(result).is_err()
                                && let Some((undo, original, _)) = transaction.take()
                            {
                                undo.rollback(&mut libraries);
                                json_config = original;
                            }
                        }
                        Job::StageCatalogExec(mutation, reply) => {
                            let Some((undo, _, asynchronous)) = transaction.as_mut() else {
                                let _ = reply.send(Err("Lua catalog transaction is not active".into()));
                                continue;
                            };
                            let reset = matches!(&mutation, Mutation::Flush { .. });
                            let defer_retirement = matches!(&mutation, Mutation::Flush { asynchronous: true });
                            let result = stage(&libraries, mutation).map(|(plan, prepared)| {
                                *asynchronous &= defer_retirement;
                                undo.apply(&mut libraries, plan);
                                if reset {
                                    json_config = super::cjson::Config::default();
                                }
                                prepared
                            }).map_err(|error| error.to_string());
                            let _ = reply.send(result);
                        }
                        Job::FinishCatalogExec { commit, reply } => {
                            if let Some((undo, original, asynchronous)) = transaction.take() {
                                if !commit {
                                    undo.rollback(&mut libraries);
                                    json_config = original;
                                    let _ = reply.send(());
                                } else if asynchronous {
                                    // ASYNC needs only publish before retiring the old VMs.
                                    let _ = reply.send(());
                                    drop(undo);
                                } else {
                                    drop(undo);
                                    let _ = reply.send(());
                                }
                            }
                        }
                        Job::List {
                            pattern,
                            code,
                            version,
                            reply,
                        } => {
                            let out = catalog::list(&libraries, pattern.as_deref(), code, version);
                            let _ = reply.send(out);
                        }
                        Job::Policy(name, reply) => {
                            let policy=libraries.values().find_map(|library| library.functions.get(&name).map(|f| f.policy));
                            let _=reply.send(policy);
                        }
                        Job::Counts(reply) => {
                            let _ = reply.send((
                                libraries.len(),
                                libraries.values().map(|library| library.functions.len()).sum(),
                            ));
                        }
                        Job::Dump(reply) => {
                            let _ = reply.send(catalog::encode(libraries.values()));
                        }
                        Job::Call { version, turn, events } => {
                            let result = (|| {
                                let frame = turn.frame();
                                let name = frame.name().to_ascii_lowercase();
                                let require_read_only = frame.argv[0].eq_ignore_ascii_case(b"FCALL_RO");
                                let (library, function) = libraries
                                    .values()
                                    .find_map(|library| Some((library, library.functions.get(&name)?)))
                                    .ok_or_else(|| invalid("Function not found"))?;
                                if let Some(reason)=function.policy.cluster_rejection(frame.in_cluster) {
                                    return Err(invalid(reason));
                                }
                                let read_only = function.policy.no_writes;
                                if let Some(reason)=frame.replica.reject(function.policy,read_only) {
                                    return Err(invalid(reason.strip_prefix('-').unwrap_or(reason)));
                                }
                                if require_read_only && !read_only {
                                    return Err(invalid("Can not execute a script with write flag using *_ro command."));
                                }
                                if frame.oom && function.policy.denies_oom() {
                                    return Err(invalid("OOM command not allowed when used memory > 'maxmemory'."));
                                }
                                let keys: Vec<_> = frame.keys().iter().map(Vec::as_slice).collect();
                                let args: Vec<_> = frame.args().iter().map(Vec::as_slice).collect();
                                turn.mark_running(&function.name, libraries.len(), libraries.values().map(|l| l.functions.len()).sum());
                                let mut out = Vec::new();
                                library.json_budget.bind_config(json_config.clone());
                                library.invoke_controlled(
                                    Some(turn.clone()),
                                    &name,
                                    &keys,
                                    &args,
                                    |lua, args, version| {
                                        let (reply, input) = std::sync::mpsc::sync_channel(0);
                                        events
                                            .send(Event::Nested {
                                                args,
                                                version,
                                                read_only,
                                                reply,
                                            })
                                            .map_err(|_| invalid("function caller disconnected"))?;
                                        let result = input
                                            .recv()
                                            .map_err(|_| invalid("function caller disconnected"))?;
                                        result.map_err(invalid)?.into_lua(lua, version)
                                    },
                                    |args| {
                                        let (reply, result) = std::sync::mpsc::sync_channel(0);
                                        events
                                            .send(Event::CheckAcl { args, reply })
                                            .map_err(|_| invalid("function caller disconnected"))?;
                                        result
                                            .recv()
                                            .map_err(|_| invalid("function caller disconnected"))?
                                            .map_err(invalid)
                                    },
                                    |value, inner| {
                                        super::replies::write(&mut out, version, inner, value)
                                    },
                                )?;
                                Ok::<_, omnilua::Error>(out)
                            })();
                            let _ = events.send(Event::Done(result.map_err(|e| {
                                super::runtime_error_message(&e, "user_function", turn.frame().name())
                            })));
                        }
                    }
                }
            })?;
        Ok(Self {
            queue,
            admitted: std::sync::Mutex::new(()),
        })
    }

    pub(crate) fn reserve(&self) -> std::io::Result<Invocation<'_>> {
        let admission = self
            .admitted
            .try_lock()
            .map_err(|_| std::io::Error::other("Lua function owner is busy or unavailable"))?;
        Ok(Invocation {
            worker: self,
            _admission: admission,
        })
    }

    pub(super) fn load(&self, source: Vec<u8>, replace: bool) -> Result<Vec<u8>, String> {
        self.load_with(source, replace, |_| Ok(()))
    }

    pub(super) fn load_with(
        &self,
        source: Vec<u8>,
        replace: bool,
        publish: impl FnOnce(Vec<u8>) -> std::io::Result<()>,
    ) -> Result<Vec<u8>, String> {
        self.mutate(Mutation::Load { source, replace }, publish)
    }

    pub(super) fn mutate(
        &self,
        mutation: Mutation,
        publish: impl FnOnce(Vec<u8>) -> std::io::Result<()>,
    ) -> Result<Vec<u8>, String> {
        let _admission = self.reserve().map_err(|error| error.to_string())?;
        let (reply, prepared) = std::sync::mpsc::sync_channel(0);
        let (decision, commit) = std::sync::mpsc::sync_channel(0);
        let (published, done) = std::sync::mpsc::sync_channel(0);
        let offline = || "Lua function owner exited".to_string();
        self.queue
            .send(Job::Mutate {
                mutation,
                reply,
                commit,
                published,
            })
            .map_err(|_| offline())?;
        let prepared = prepared.recv().map_err(|_| offline())??;
        publish(prepared.raw).map_err(|e| e.to_string())?;
        decision.send(true).map_err(|_| offline())?;
        done.recv().map_err(|_| offline())?;
        Ok(prepared.name)
    }
}

impl CatalogExec<'_> {
    pub(super) fn stage(
        &mut self,
        mutation: Mutation,
    ) -> std::io::Result<Result<Prepared, String>> {
        let (reply, result) = std::sync::mpsc::sync_channel(0);
        self.worker
            .queue
            .send(Job::StageCatalogExec(mutation, reply))
            .map_err(|_| std::io::Error::other("Lua function owner exited"))?;
        let prepared = result
            .recv()
            .map_err(|_| std::io::Error::other("Lua function owner exited"))?;
        self.changed |= prepared.is_ok();
        Ok(prepared)
    }

    pub(crate) fn changed(&self) -> bool {
        self.changed
    }

    fn finish(&mut self, commit: bool) -> std::io::Result<()> {
        self.finished = true;
        let (reply, result) = std::sync::mpsc::sync_channel(0);
        self.worker
            .queue
            .send(Job::FinishCatalogExec { commit, reply })
            .map_err(|_| std::io::Error::other("Lua function owner exited"))?;
        result
            .recv()
            .map_err(|_| std::io::Error::other("Lua catalog transaction is not active"))
    }

    pub(crate) fn commit(mut self) -> std::io::Result<()> {
        self.finish(true)
    }
}

impl Drop for CatalogExec<'_> {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.finish(false);
        }
    }
}

impl Invocation<'_> {
    pub(super) fn catalog_exec(&self) -> std::io::Result<CatalogExec<'_>> {
        self.observe(Job::BeginCatalogExec)??;
        Ok(CatalogExec {
            worker: self.worker,
            finished: false,
            changed: false,
        })
    }

    fn observe<T>(
        &self,
        job: impl FnOnce(std::sync::mpsc::SyncSender<T>) -> Job,
    ) -> std::io::Result<T> {
        let (reply, output) = std::sync::mpsc::sync_channel(0);
        let offline = || std::io::Error::other("Lua function owner exited");
        self.worker.queue.send(job(reply)).map_err(|_| offline())?;
        output.recv().map_err(|_| offline())
    }

    pub(super) fn policy(&self, name: &[u8]) -> std::io::Result<Option<Policy>> {
        self.observe(|reply| Job::Policy(name.to_ascii_lowercase(), reply))
    }

    pub(super) fn counts(&self) -> std::io::Result<(usize, usize)> {
        self.observe(Job::Counts)
    }

    pub(super) fn dump(&self) -> std::io::Result<Vec<u8>> {
        self.observe(Job::Dump)?
    }

    pub(super) fn list(
        &self,
        pattern: Option<Vec<u8>>,
        code: bool,
        version: RespVersion,
    ) -> std::io::Result<Vec<u8>> {
        self.observe(|reply| Job::List {
            pattern,
            code,
            version,
            reply,
        })
    }

    #[cfg(test)]
    pub(super) fn call(
        &self,
        name: Vec<u8>,
        keys: Vec<Vec<u8>>,
        args: Vec<Vec<u8>>,
        version: RespVersion,
        read_only: bool,
        mut host: impl FnMut(
            &[Vec<u8>],
            RespVersion,
            bool,
        ) -> std::io::Result<Result<Vec<u8>, &'static str>>,
    ) -> std::io::Result<Result<Vec<u8>, String>> {
        let registry = super::interrupt::Registry::default();
        let count = keys.len();
        let verb = if read_only {
            b"FCALL_RO".to_vec()
        } else {
            b"FCALL".to_vec()
        };
        let mut argv = vec![verb, name, count.to_string().into_bytes()];
        argv.extend(keys);
        argv.extend(args);
        let invocation = registry
            .begin_function(super::interrupt::FunctionFrame {
                argv,
                key_count: count,
                in_cluster: false,
                oom: false,
                replica: super::ScriptReplica::default(),
            })
            .unwrap();
        self.call_controlled(
            version,
            invocation.token().clone(),
            |args, inner, read_only| {
                host(args, inner, read_only)
                    .map(|result| result.map(super::replies::FunctionReply::Encoded))
            },
        )
    }

    pub(super) fn call_controlled(
        &self,
        version: RespVersion,
        turn: std::sync::Arc<super::interrupt::Turn>,
        mut host: impl FnMut(&[Vec<u8>], RespVersion, bool) -> std::io::Result<NestedReply>,
    ) -> std::io::Result<Result<Vec<u8>, String>> {
        let offline = |_| std::io::Error::other("Lua function owner exited");
        let (events, receiver) = std::sync::mpsc::sync_channel(0);
        self.worker
            .queue
            .send(Job::Call {
                version,
                turn,
                events,
            })
            .map_err(offline)?;
        let mut host_error = None;
        loop {
            match receiver
                .recv()
                .map_err(|_| std::io::Error::other("Lua function owner exited"))?
            {
                Event::Nested {
                    args,
                    version,
                    read_only,
                    reply,
                } => {
                    let result = if host_error.is_some() {
                        Err("script storage error")
                    } else {
                        match host(&args, version, read_only) {
                            Ok(result) => result,
                            Err(error) => {
                                host_error = Some(error);
                                Err("script storage error")
                            }
                        }
                    };
                    reply
                        .send(result)
                        .map_err(|_| std::io::Error::other("Lua function owner exited"))?;
                }
                // The caller thread owns the session authority. The VM owner
                // does not have the caller's thread-local ACL context.
                Event::CheckAcl { args, reply } => reply
                    .send(if host_error.is_some() {
                        Err("script storage error")
                    } else {
                        super::vm::check_command_acl(&args)
                    })
                    .map_err(|_| std::io::Error::other("Lua function owner exited"))?,
                Event::Done(result) => return host_error.map_or(Ok(result), Err),
            }
        }
    }
}

pub(crate) fn validate_catalog(sources: &[Vec<u8>]) -> std::io::Result<()> {
    catalog::compile(sources)
        .map(|_| ())
        .map_err(|e| std::io::Error::other(e.to_string()))
}
