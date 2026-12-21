//! Function registration and execution on the owning thread.
use super::vm::{MAX_ARGUMENTS, MAX_BYTES, MAX_SOURCE, bootstrap, invalid, run_with_hooks};
use crate::resp_codec::RespVersion;
use omnilua::{Function, Lua, Sandbox, Table, Value, Variadic};
use std::collections::BTreeMap;

mod catalog;
use catalog::stage;
pub(super) use catalog::{Mutation, RestorePolicy};

const MAX_FUNCTIONS: usize = 128;
const CALLBACKS: &str = "nazo-private-lua-function-callbacks";

pub(super) struct LibraryVm {
    name: Vec<u8>,
    source: Vec<u8>,
    functions: BTreeMap<Vec<u8>, Registered>,
    sandbox: Sandbox,
    json_budget: super::cjson::JsonBudget,
    msgpack_budget: super::msgpack::Budget,
    string_budget: super::strings::Budget,
    lua: Lua,
}

struct Registered {
    name: Vec<u8>,
    callback: Function,
    description: Option<Vec<u8>>,
    read_only: bool,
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
                read_only: false,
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
                    let mut read_only = false;
                    for index in 1.. {
                        match values.raw_get::<_, Value>(index)? {
                            Value::Nil => break,
                            Value::String(flag)
                                if flag.as_bytes()?.eq_ignore_ascii_case(b"no-writes") =>
                            {
                                read_only = true
                            }
                            _ => return Err(invalid("unknown or unsupported function flag")),
                        }
                    }
                    flags = Some(read_only);
                }
                _ => return Err(invalid("unknown, duplicate or invalid function argument")),
            }
        }
        Ok(Self {
            name: name.ok_or_else(|| invalid("function name is required"))?,
            callback: callback.ok_or_else(|| invalid("function callback is required"))?,
            description,
            read_only: flags.unwrap_or_default(),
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
        let body = &body[1..];
        let name = shebang
            .strip_prefix(b"#!lua name=")
            .filter(|name| valid_name(name))
            .ok_or_else(|| invalid("invalid library metadata"))?;
        if body.starts_with(b"\x1b") {
            return Err(invalid("invalid library source"));
        }

        let (lua, sandbox) = bootstrap()?;
        let mut functions = BTreeMap::new();
        let redis = lua.create_table()?;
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
            lua.globals().raw_set("redis", redis.clone())?;
            lua.load(body).set_name("user_function_library").exec()
        });
        redis.raw_set("register_function", Value::Nil)?;
        result?;
        if functions.is_empty() {
            return Err(invalid("no functions registered"));
        }
        super::bit::install(&lua)?;
        let json_budget = super::cjson::install(&lua)?;
        let msgpack_budget = super::msgpack::install(&lua)?;
        let string_budget = super::strings::install(&lua)?;
        let redis = lua.create_table()?;
        for name in [
            "call",
            "pcall",
            "acl_check_cmd",
            "setresp",
            "sha1hex",
            "status_reply",
            "error_reply",
        ] {
            let trampoline = lua.create_function(move |lua, args: Variadic<Value>| {
                let hooks: Table = lua.named_registry_value(CALLBACKS)?;
                let hook: Function = hooks.raw_get(name)?;
                hook.call::<_, Variadic<Value>>(args)
            })?;
            redis.raw_set(name, trampoline)?;
        }
        lua.globals().raw_set("redis", redis)?;
        Ok(Self {
            name: name.to_vec(),
            source: source.to_vec(),
            functions,
            sandbox,
            json_budget,
            msgpack_budget,
            string_budget,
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
        self.invoke_scoped(
            name,
            keys,
            args,
            |_, _, _| Err(invalid("Redis command requires an invocation host")),
            |_| Err(invalid("ACL check requires an invocation host")),
            |value, _| Ok(value),
        )
    }

    fn invoke_scoped<T>(
        &self,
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
        self.lua
            .set_named_registry_value(CALLBACKS, hooks.clone())?;
        let result = run_with_hooks(
            &self.lua,
            hooks,
            call,
            acl,
            |_| callback.call((table(keys)?, table(args)?)),
            finish,
        );
        self.lua.unset_named_registry_value(CALLBACKS)?;
        result
    }
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/function_vm.rs"]
mod tests;

/// Dedicated owner keeps non-Send interpreter handles on their creation thread.
/// This is internal; the caller owns the nested Redis transaction.
pub(super) struct Worker {
    queue: std::sync::mpsc::SyncSender<Job>,
    admitted: std::sync::Mutex<()>,
}
pub(super) struct Invocation<'a> {
    worker: &'a Worker,
    _admission: std::sync::MutexGuard<'a, ()>,
}

struct Prepared {
    name: Vec<u8>,
    raw: Vec<u8>,
}
type PreparedReply = std::sync::mpsc::SyncSender<Result<Prepared, String>>;
type NestedReply = Result<Vec<u8>, &'static str>;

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
    List {
        pattern: Option<Vec<u8>>,
        code: bool,
        version: RespVersion,
        reply: std::sync::mpsc::SyncSender<Vec<u8>>,
    },
    Counts(std::sync::mpsc::SyncSender<(usize, usize)>),
    Call {
        name: Vec<u8>,
        keys: Vec<Vec<u8>>,
        args: Vec<Vec<u8>>,
        version: RespVersion,
        require_read_only: bool,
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
                        Job::List {
                            pattern,
                            code,
                            version,
                            reply,
                        } => {
                            let out = catalog::list(&libraries, pattern.as_deref(), code, version);
                            let _ = reply.send(out);
                        }
                        Job::Counts(reply) => {
                            let _ = reply.send((
                                libraries.len(),
                                libraries.values().map(|library| library.functions.len()).sum(),
                            ));
                        }
                        Job::Call {
                            mut name,
                            keys,
                            args,
                            version,
                            require_read_only,
                            events,
                        } => {
                            name.make_ascii_lowercase();
                            let result = (|| {
                                let (library, function) = libraries
                                    .values()
                                    .find_map(|library| Some((library, library.functions.get(&name)?)))
                                    .ok_or_else(|| invalid("Function not found"))?;
                                let read_only = function.read_only;
                                if require_read_only && !read_only {
                                    return Err(invalid("Can not execute a script with write flag using *_ro command."));
                                }
                                let keys: Vec<_> = keys.iter().map(Vec::as_slice).collect();
                                let args: Vec<_> = args.iter().map(Vec::as_slice).collect();
                                let mut out = Vec::new();
                                library.json_budget.bind_config(json_config.clone());
                                library.invoke_scoped(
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
                                        super::nested_reply(lua, &result.map_err(invalid)?, version)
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
                            let _ = events.send(Event::Done(result.map_err(|e| e.to_string())));
                        }
                    }
                }
            })?;
        Ok(Self {
            queue,
            admitted: std::sync::Mutex::new(()),
        })
    }

    pub(super) fn reserve(&self) -> std::io::Result<Invocation<'_>> {
        let admission = self
            .admitted
            .try_lock()
            .map_err(|_| std::io::Error::other("Lua function owner is busy or unavailable"))?;
        Ok(Invocation {
            worker: self,
            _admission: admission,
        })
    }

    pub(super) fn counts(&self) -> std::io::Result<Option<(usize, usize)>> {
        use std::sync::TryLockError;
        let _admission = match self.admitted.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Poisoned(_)) => {
                return Err(std::io::Error::other("Lua function owner unavailable"));
            }
        };
        let (reply, output) = std::sync::mpsc::sync_channel(0);
        let offline = || std::io::Error::other("Lua function owner exited");
        self.queue.send(Job::Counts(reply)).map_err(|_| offline())?;
        output.recv().map(Some).map_err(|_| offline())
    }

    pub(super) fn list(
        &self,
        pattern: Option<Vec<u8>>,
        code: bool,
        version: RespVersion,
    ) -> std::io::Result<Vec<u8>> {
        let _admission = self.reserve()?;
        let (reply, output) = std::sync::mpsc::sync_channel(0);
        let offline = || std::io::Error::other("Lua function owner exited");
        self.queue
            .send(Job::List {
                pattern,
                code,
                version,
                reply,
            })
            .map_err(|_| offline())?;
        output.recv().map_err(|_| offline())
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

impl Invocation<'_> {
    pub(super) fn call(
        &self,
        name: Vec<u8>,
        keys: Vec<Vec<u8>>,
        args: Vec<Vec<u8>>,
        version: RespVersion,
        require_read_only: bool,
        mut host: impl FnMut(&[Vec<u8>], RespVersion, bool) -> std::io::Result<NestedReply>,
    ) -> std::io::Result<Result<Vec<u8>, String>> {
        let offline = |_| std::io::Error::other("Lua function owner exited");
        let (events, receiver) = std::sync::mpsc::sync_channel(0);
        self.worker
            .queue
            .send(Job::Call {
                name,
                keys,
                args,
                version,
                require_read_only,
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
