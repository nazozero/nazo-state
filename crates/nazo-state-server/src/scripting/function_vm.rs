//! Function registration and execution on the owning thread.
use super::vm::{MAX_ARGUMENTS, MAX_BYTES, MAX_SOURCE, bootstrap, invalid};
use omnilua::{Function, Lua, Sandbox, Table, Value, Variadic};
use std::collections::BTreeMap;

const MAX_FUNCTIONS: usize = 128;

pub(super) struct LibraryVm {
    name: Vec<u8>,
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
        Ok(Self {
            name: name.to_vec(),
            functions,
            sandbox,
            lua,
        })
    }

    pub(super) fn name(&self) -> &[u8] {
        &self.name
    }

    pub(super) fn invoke(
        &self,
        name: &[u8],
        keys: &[&[u8]],
        args: &[&[u8]],
    ) -> omnilua::Result<Value> {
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
        callback.call((table(keys)?, table(args)?))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/function_vm.rs"]
mod tests;

/// Dedicated owner keeps non-Send interpreter handles on their creation thread.
/// This is internal and does not yet run nested Redis commands.
pub(super) struct Worker(std::sync::mpsc::SyncSender<Job>);

type Reply = std::sync::mpsc::SyncSender<Result<Vec<u8>, String>>;

enum Job {
    Load {
        source: Vec<u8>,
        replace: bool,
        reply: Reply,
    },
    Call {
        name: Vec<u8>,
        keys: Vec<Vec<u8>>,
        args: Vec<Vec<u8>>,
        version: crate::resp_codec::RespVersion,
        reply: Reply,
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
                        } => {
                            let result = load_candidate(&mut libraries, &source, replace);
                            let _ = reply.send(result.map_err(|e| e.to_string()));
                        }
                        Job::Call {
                            name,
                            keys,
                            args,
                            version,
                            reply,
                        } => {
                            let result = (|| {
                                let library = libraries
                                    .values()
                                    .find(|library| library.functions.contains_key(&name))
                                    .ok_or_else(|| invalid("function not found"))?;
                                let keys: Vec<_> = keys.iter().map(Vec::as_slice).collect();
                                let args: Vec<_> = args.iter().map(Vec::as_slice).collect();
                                let value = library.invoke(&name, &keys, &args)?;
                                let mut out = Vec::new();
                                super::replies::write(
                                    &mut out,
                                    version,
                                    crate::resp_codec::RespVersion::Resp2,
                                    value,
                                )?;
                                Ok::<_, omnilua::Error>(out)
                            })();
                            let _ = reply.send(result.map_err(|e| e.to_string()));
                        }
                    }
                }
            })?;
        Ok(Self(queue))
    }

    fn request(&self, make_job: impl FnOnce(Reply) -> Job) -> Result<Vec<u8>, String> {
        let (reply, output) = std::sync::mpsc::sync_channel(1);
        self.0
            .send(make_job(reply))
            .map_err(|_| "Lua function owner exited".to_string())?;
        output
            .recv()
            .map_err(|_| "Lua function owner exited".to_string())?
    }

    pub(super) fn load(&self, source: Vec<u8>, replace: bool) -> Result<Vec<u8>, String> {
        self.request(|reply| Job::Load {
            source,
            replace,
            reply,
        })
    }

    pub(super) fn call(
        &self,
        name: Vec<u8>,
        keys: Vec<Vec<u8>>,
        args: Vec<Vec<u8>>,
        version: crate::resp_codec::RespVersion,
    ) -> Result<Vec<u8>, String> {
        self.request(|reply| Job::Call {
            name,
            keys,
            args,
            version,
            reply,
        })
    }
}

fn load_candidate(
    libraries: &mut BTreeMap<Vec<u8>, LibraryVm>,
    source: &[u8],
    replace: bool,
) -> omnilua::Result<Vec<u8>> {
    const MAX_LIBRARIES: usize = 8;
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
    libraries.insert(name.clone(), candidate);
    Ok(name)
}
