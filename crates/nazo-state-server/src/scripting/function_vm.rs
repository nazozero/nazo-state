//! Function registration and execution on the owning thread.
use super::vm::{MAX_ARGUMENTS, MAX_BYTES, MAX_SOURCE, bootstrap, invalid, run_with_hooks};
use crate::resp_codec::RespVersion;
use omnilua::{Function, Lua, Sandbox, Table, Value, Variadic};
use std::collections::BTreeMap;

const MAX_FUNCTIONS: usize = 128;
const CALLBACKS: &str = "nazo-private-lua-function-callbacks";

pub(super) struct LibraryVm {
    name: Vec<u8>,
    source: Vec<u8>,
    functions: BTreeMap<Vec<u8>, Function>,
    sandbox: Sandbox,
    lua: Lua,
}

fn valid_name(name: &[u8]) -> bool {
    !name.is_empty() && name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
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
                let args = args.into_vec();
                let [Value::String(name), Value::Function(callback)] = args.as_slice() else {
                    return Err(invalid("expected a name and a callback"));
                };
                let name = name.as_bytes()?;
                if !valid_name(&name) {
                    return Err(invalid("invalid function name"));
                }
                if functions.contains_key(&name) || functions.len() == MAX_FUNCTIONS {
                    return Err(invalid("duplicate function name or registration limit"));
                }
                functions.insert(name, callback.clone());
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
        let redis = lua.create_table()?;
        for name in [
            "call",
            "pcall",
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
            |value, _| Ok(value),
        )
    }

    fn invoke_scoped<T>(
        &self,
        name: &[u8],
        keys: &[&[u8]],
        args: &[&[u8]],
        call: impl FnMut(&Lua, Vec<Vec<u8>>, RespVersion) -> omnilua::Result<Value>,
        finish: impl FnOnce(Value, RespVersion) -> omnilua::Result<T>,
    ) -> omnilua::Result<T> {
        let callback = self
            .functions
            .get(name)
            .ok_or_else(|| invalid("function not found"))?;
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
    Nested {
        args: Vec<Vec<u8>>,
        version: RespVersion,
        reply: std::sync::mpsc::SyncSender<NestedReply>,
    },
    Done(Result<Vec<u8>, String>),
}

enum Job {
    Load {
        source: Vec<u8>,
        replace: bool,
        reply: PreparedReply,
        commit: std::sync::mpsc::Receiver<bool>,
        published: std::sync::mpsc::SyncSender<()>,
    },
    Call {
        name: Vec<u8>,
        keys: Vec<Vec<u8>>,
        args: Vec<Vec<u8>>,
        version: RespVersion,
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
                while let Ok(job) = jobs.recv() {
                    match job {
                        Job::Load {
                            source,
                            replace,
                            reply,
                            commit,
                            published,
                        } => {
                            let staged = (|| {
                                use crate::rdb::function_payload as codec;
                                let candidate = prepare_library(&libraries, &source, replace)?;
                                let name = candidate.name().to_vec();
                                let sources: Vec<_> = libraries
                                    .iter()
                                    .filter(|(other, _)| *other != &name)
                                    .map(|(_, library)| library.source.as_slice())
                                    .chain([candidate.source.as_slice()])
                                    .collect();
                                let raw =
                                    codec::encode(&sources, codec::MAX_LIBRARIES, codec::MAX_BYTES)
                                        .map_err(|e| invalid(&e.to_string()))?;
                                Ok::<_, omnilua::Error>((candidate, Prepared { name, raw }))
                            })();
                            match staged {
                                Ok((candidate, prepared)) => {
                                    let name = prepared.name.clone();
                                    if reply.send(Ok(prepared)).is_ok() && commit.recv() == Ok(true)
                                    {
                                        libraries.insert(name, candidate);
                                        let _ = published.send(());
                                    }
                                }
                                Err(error) => {
                                    let _ = reply.send(Err(error.to_string()));
                                }
                            }
                        }
                        Job::Call {
                            name,
                            keys,
                            args,
                            version,
                            events,
                        } => {
                            let result = (|| {
                                let library = libraries
                                    .values()
                                    .find(|library| library.functions.contains_key(&name))
                                    .ok_or_else(|| invalid("function not found"))?;
                                let keys: Vec<_> = keys.iter().map(Vec::as_slice).collect();
                                let args: Vec<_> = args.iter().map(Vec::as_slice).collect();
                                let mut out = Vec::new();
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
                                                reply,
                                            })
                                            .map_err(|_| invalid("function caller disconnected"))?;
                                        let result = input
                                            .recv()
                                            .map_err(|_| invalid("function caller disconnected"))?;
                                        super::nested_reply(lua, &result.map_err(invalid)?, version)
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

    pub(super) fn load(&self, source: Vec<u8>, replace: bool) -> Result<Vec<u8>, String> {
        self.load_with(source, replace, |_| Ok(()))
    }

    pub(super) fn load_with(
        &self,
        source: Vec<u8>,
        replace: bool,
        publish: impl FnOnce(Vec<u8>) -> std::io::Result<()>,
    ) -> Result<Vec<u8>, String> {
        let _admission = self.reserve().map_err(|error| error.to_string())?;
        let (reply, prepared) = std::sync::mpsc::sync_channel(0);
        let (decision, commit) = std::sync::mpsc::sync_channel(0);
        let (published, done) = std::sync::mpsc::sync_channel(0);
        let offline = || "Lua function owner exited".to_string();
        self.queue
            .send(Job::Load {
                source,
                replace,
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
        mut host: impl FnMut(&[Vec<u8>], RespVersion) -> std::io::Result<NestedReply>,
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
                    reply,
                } => {
                    let result = if host_error.is_some() {
                        Err("script storage error")
                    } else {
                        match host(&args, version) {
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
                Event::Done(result) => return host_error.map_or(Ok(result), Err),
            }
        }
    }
}

pub(crate) fn validate_catalog(sources: &[Vec<u8>]) -> std::io::Result<()> {
    let mut libraries = BTreeMap::new();
    for source in sources {
        let candidate = prepare_library(&libraries, source, false)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        libraries.insert(candidate.name().to_vec(), candidate);
    }
    Ok(())
}

fn prepare_library(
    libraries: &BTreeMap<Vec<u8>, LibraryVm>,
    source: &[u8],
    replace: bool,
) -> omnilua::Result<LibraryVm> {
    use crate::rdb::function_payload::MAX_LIBRARIES;
    let candidate = LibraryVm::load(source)?;
    let name = candidate.name().to_vec();
    if libraries.contains_key(&name) {
        if !replace {
            return Err(invalid("library already exists"));
        }
    } else if libraries.len() == MAX_LIBRARIES {
        return Err(invalid("function library limit exceeded"));
    }
    for (_, library) in libraries.iter().filter(|(other, _)| *other != &name) {
        if candidate
            .functions
            .keys()
            .any(|name| library.functions.contains_key(name))
        {
            return Err(invalid("function already exists"));
        }
    }
    Ok(candidate)
}
