//! Each invocation gets a fresh Lua 5.1 environment. Only explicitly installed
//! globals are reachable from user code. User-provided chunks are always text.
use crate::{
    engine::{Engine, execute_version},
    resp::{self, Args},
    resp_codec::{self, Frame, Limits, RespVersion},
};
mod api;
#[cfg(test)]
mod busy_tests;
#[cfg(test)]
mod compiled_body_tests;
#[cfg(test)]
mod compiled_image_tests;
mod protected;
mod random;
use omnilua::{
    BudgetBuffer, Error as LuaError, Function as LuaFunction, Lua, LuaString, Result, Table, Value,
    Variadic,
};
pub(super) use protected::Bootstrap;
pub(super) use random::Random;
use std::{io::Write, sync::Arc};
type MultiValue = Variadic<Value>;
const CALLBACKS: &str = "nazo.redis.callbacks";
fn forward(lua: &Lua, name: &'static str) -> Result<LuaFunction> {
    // The registry roots the table without a Rust callback retaining a strong
    // Lua/Table handle back to its own state. A native trampoline also keeps
    // Lua 5.1's caller frame when user code tail-calls redis.call.
    lua.create_function(move |lua, args: MultiValue| {
        lua.named_registry_value::<Table>(CALLBACKS)?
            .raw_get::<_, LuaFunction>(name)?
            .call::<_, MultiValue>(args)
    })
}
pub(super) type Function = usize;
use std::cell::Cell;

fn memory_boundary<T>(run: impl FnOnce() -> Result<T>) -> Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
        Ok(result) => result,
        Err(payload) if payload.is::<omnilua::MemoryLimit>() => {
            Err(omnilua::LuaError::Memory.into())
        }
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

pub(super) fn lua_error(s: impl std::fmt::Display) -> LuaError {
    omnilua::LuaError::runtime(format_args!("{s}")).into()
}
#[derive(Debug)]
pub(super) struct Error {
    pub(super) message: String,
    pub(super) trace: String,
    pub(super) syntax: bool,
    pub(super) reply: bool,
    pub(super) ignore_error_stats: bool,
}
impl Error {
    pub(super) fn runtime(s: impl Into<String>) -> Self {
        Self {
            message: s.into(),
            trace: String::new(),
            syntax: false,
            reply: false,
            ignore_error_stats: false,
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl From<LuaError> for Error {
    fn from(value: LuaError) -> Self {
        // Redis command failures are Lua tables, so the outer error handler
        // and xpcall retain their arbitrary reply code when rethrowing them.
        // The public Error roots this payload while its fields are inspected.
        let reply = if let omnilua::LuaError::Runtime(payload) = value.kind() {
            payload.as_table().map(|table| {
                table
                    .get_str_bytes(b"err")
                    .as_string()
                    .map(|text| String::from_utf8_lossy(text.as_bytes()).into_owned())
                    .unwrap_or_else(|| "ERR unknown error".to_owned())
            })
        } else {
            None
        };
        Self {
            syntax: matches!(
                value.kind(),
                omnilua::LuaError::Syntax(_) | omnilua::LuaError::SyntaxMsg(_)
            ),
            reply: reply.is_some(),
            message: reply.unwrap_or_else(|| value.message_lossy()),
            trace: value.traceback_lossy().unwrap_or_default(),
            ignore_error_stats: false,
        }
    }
}
impl std::error::Error for Error {}
type VmResult<T> = std::result::Result<T, Error>;

pub(super) struct Vm {
    lua: Lua,
    sandbox: omnilua::Sandbox,
    env: Table,
    base: Table,
    api: Table,
    calls: Table,
    loading: LuaFunction,
    functions: std::cell::RefCell<BudgetBuffer<LuaFunction>>,
    pub(super) running: std::sync::Arc<super::Running>,
}
pub(super) struct Mode<'scope, 'catalog> {
    pub(super) readonly: bool,
    pub(super) flags: super::Flags,
    pub(super) admission: super::Admission,
    pub(super) client: RespVersion,
    pub(super) function: bool,
    pub(super) context: Option<super::Context<'scope, 'catalog>>,
}

impl Vm {
    pub(super) fn new(bootstrap: &Bootstrap) -> VmResult<Self> {
        Self::with_config(Arc::default(), Arc::default(), bootstrap)
    }
    pub(super) fn with_config(
        config: Arc<nazo_lua_libraries::Config>,
        random: Arc<Random>,
        bootstrap: &Bootstrap,
    ) -> VmResult<Self> {
        memory_boundary(|| Self::create(config, random, bootstrap)).map_err(Into::into)
    }
    fn create(
        config: Arc<nazo_lua_libraries::Config>,
        random: Arc<Random>,
        bootstrap: &Bootstrap,
    ) -> Result<Self> {
        let running = Arc::<super::Running>::default();
        let stop = running.clone();
        let mut runtime = omnilua::LuaRuntime::with_hooks_versioned(
            omnilua::HostHooks::default(),
            omnilua::LuaVersion::V51,
        )?;
        runtime.state_mut().global_mut().execution_observer = Some(Arc::new(move || {
            stop.check().map_err(omnilua::LuaError::from)
        }));
        let lua = runtime.into_lua();
        lua.set_capture_tracebacks(true);
        let sandbox = lua.install_sandbox(omnilua::SandboxConfig {
            instruction_limit: None,
            memory_limit_bytes: Some(64 * 1024 * 1024),
            check_interval: 10_000,
            remove_globals: Vec::new(),
        })?;
        let base = lua.create_table()?;
        let globals = lua.globals();
        for name in [
            "assert",
            "error",
            "ipairs",
            "next",
            "pairs",
            "pcall",
            "select",
            "tonumber",
            "tostring",
            "type",
            "unpack",
            "xpcall",
            "rawget",
            "rawset",
            "collectgarbage",
            "gcinfo",
            "coroutine",
            "rawequal",
            "getmetatable",
            "setmetatable",
            "math",
            "string",
            "table",
            "_VERSION",
        ] {
            base.raw_set(name, globals.raw_get::<_, Value>(name)?)?;
        }
        let math = base.raw_get::<_, Table>("math")?;
        random.install(&lua, &math)?;
        let api = lua.create_table()?;
        api.raw_set(
            "sha1hex",
            lua.create_function(|_, text: LuaString| Ok(super::digest(&text.as_budget_bytes()?)))?,
        )?;
        for (name, key) in [("status_reply", "ok"), ("error_reply", "err")] {
            api.raw_set(
                name,
                lua.create_function(move |lua, text: LuaString| {
                    let t = lua.create_table()?;
                    if key == "err" {
                        let bytes = text.as_budget_bytes()?;
                        if !bytes.contains(&b' ') {
                            let mut message = BudgetBuffer::from_slice(b"ERR ");
                            message.extend_from_slice(&bytes);
                            t.raw_set(key, lua.create_string(&message)?)?;
                        } else {
                            t.raw_set(key, text)?;
                        }
                    } else {
                        t.raw_set(key, text)?;
                    }
                    Ok(t)
                })?,
            )?;
        }
        // Stable native forwarding functions let upvalues keep redis.call
        // across invocations. Only the private current callbacks are scoped to
        // the borrowed engine; the public functions never become stale.
        let calls = lua.create_table()?;
        lua.set_named_registry_value(CALLBACKS, calls.clone())?;
        calls.raw_set("base_pcall", base.raw_get::<_, LuaFunction>("pcall")?)?;
        calls.raw_set("base_tostring", base.raw_get::<_, LuaFunction>("tostring")?)?;
        // Redis keeps its older string-shaped pcall failure while xpcall
        // receives the actual table. A native forwarding function preserves
        // caller frames and avoids a callback retaining its own VM strongly.
        base.raw_set(
            "pcall",
            lua.create_function(|lua, args: MultiValue| {
                let callbacks = lua.named_registry_value::<Table>(CALLBACKS)?;
                let mut result = callbacks
                    .raw_get::<_, LuaFunction>("base_pcall")?
                    .call::<_, MultiValue>(args)?;
                if matches!(result.first(), Some(Value::Boolean(false)))
                    && let Some(Value::Table(error)) = result.get(1)
                {
                    let message = error.get::<_, Value>("err")?;
                    if matches!(
                        message,
                        Value::String(_) | Value::Integer(_) | Value::Number(_)
                    ) {
                        result[1] = message;
                    } else {
                        result.push(message);
                    }
                }
                Ok(result)
            })?,
        )?;
        for name in ["call", "pcall", "setresp", "set_repl"] {
            api.raw_set(name, forward(&lua, name)?)?;
        }
        api::install(&lua, &api)?;
        base.raw_set("redis", api.clone())?;
        for (name, library) in nazo_lua_libraries::load(&lua, config)? {
            base.raw_set(name, library)?;
        }
        let os = lua.create_table()?;
        os.raw_set(
            "clock",
            lua.create_function(|_, _: MultiValue| cpu_clock())?,
        )?;
        base.raw_set("os", os)?;
        api.raw_set("REDIS_VERSION", "8.12.0")?;
        api.raw_set("REDIS_VERSION_NUM", 0x080c00_i64)?;
        for (name, value) in [
            ("LOG_DEBUG", 0),
            ("LOG_VERBOSE", 1),
            ("LOG_NOTICE", 2),
            ("LOG_WARNING", 3),
        ] {
            api.raw_set(name, value)?;
        }
        api.raw_set(
            "log",
            lua.create_function(|lua, args: MultiValue| {
                let Some(level) = args.first() else {
                    return Err(lua_error("redis.log() requires two arguments or more."));
                };
                let level = match level {
                    Value::Integer(n) => *n,
                    Value::Number(n) => *n as i64,
                    _ => return Err(lua_error("First argument must be a number (log level).")),
                };
                if args.len() < 2 {
                    return Err(lua_error("redis.log() requires two arguments or more."));
                }
                if !(0..=3).contains(&level) {
                    return Err(lua_error("Invalid debug level."));
                }
                let mut message = BudgetBuffer::new();
                for value in args.into_iter().skip(1) {
                    let bytes = match value {
                        Value::String(text) => text.as_budget_bytes()?,
                        value @ (Value::Integer(_) | Value::Number(_)) => lua
                            .globals()
                            .get::<_, LuaFunction>("tostring")?
                            .call::<_, LuaString>(value)?
                            .as_budget_bytes()?,
                        _ => continue,
                    };
                    if !message.is_empty() {
                        message.push(b' ');
                    }
                    message.extend_from_slice(&bytes);
                }
                eprintln!("[lua:{level}] {}", omnilua::LossyBytes(&message));
                Ok(())
            })?,
        )?;
        #[cfg(test)]
        busy_tests::install(&lua, &base)?;
        let (env, loading) = protected::install(&lua, &base, &api, bootstrap)?;
        let functions = lua.with_memory_budget(|| Ok(BudgetBuffer::new()))?;
        Ok(Self {
            lua,
            sandbox,
            env,
            base,
            api,
            calls,
            loading,
            functions: std::cell::RefCell::new(functions),
            running,
        })
    }

    fn compiled(&self, source: &[u8], name: &str) -> Result<LuaFunction> {
        if source.first() == Some(&0x1b) {
            return Err(omnilua::LuaError::syntax(format_args!(
                "attempt to load a binary chunk (mode is 't')"
            ))
            .into());
        }
        self.lua
            .load(source)
            .set_name(name)
            .set_environment(self.env.clone())
            .into_function()
    }
    pub(super) fn compile(&self, source: &[u8]) -> VmResult<Function> {
        self.lua
            .with_memory_budget(|| {
                let function = self.compiled(source, "@user_script")?;
                Ok(self.store_function(function))
            })
            .map_err(Into::into)
    }

    fn store_function(&self, function: LuaFunction) -> Function {
        let mut functions = self.functions.borrow_mut();
        let index = functions.len();
        functions.push(function);
        index
    }

    /// Only internally exported bytes reach this path. User input still goes
    /// through compiled(), whose text-only boundary remains unchanged.
    pub(super) fn compile_image(&self, bytes: &[u8]) -> VmResult<Function> {
        self.lua
            .with_memory_budget(|| {
                // V51 undump's string temporary is an ordinary Vec. A complete
                // internally generated image bounds each sequential temporary;
                // retain this conservative charge for the entire import as well
                // as the loader's existing source-copy and fresh GC charges.
                let _temporary = omnilua::MemoryReservation::for_current(bytes.len());
                let function = self
                    .lua
                    .load(bytes)
                    .set_name("@user_script")
                    .set_environment(self.env.clone())
                    .into_function()?;
                Ok(self.store_function(function))
            })
            .map_err(Into::into)
    }

    pub(super) fn export_image(
        &self,
        function: Function,
        maximum: usize,
    ) -> Option<(Vec<u8>, omnilua::MemoryReservation)> {
        // Export is optional. A refusal must not turn a successfully compiled
        // original source into a new error or make a larger VM allowance.
        self.functions.borrow()[function]
            .try_dump_lua51(maximum)
            .ok()
            .flatten()
    }

    pub(super) fn invoke(
        &self,
        function: &Function,
        (source_keys, argv): (&[&[u8]], &[&[u8]]),
        db: &impl Engine,
        mode: Mode<'_, '_>,
        missing: &std::cell::RefCell<Option<Vec<u8>>>,
    ) -> VmResult<Vec<u8>> {
        self.sandbox.reset();
        let mut caught = None;
        self.lua
            .with_memory_budget(|| {
                self.invoke_inner(
                    function,
                    (source_keys, argv),
                    db,
                    mode,
                    missing,
                    &mut caught,
                )
            })
            .map_err(|error| caught.unwrap_or_else(|| self.runtime_error(error)))
    }
    fn table_error(&self, error: &LuaError) -> Result<Option<Error>> {
        if !matches!(error.kind(), omnilua::LuaError::Runtime(payload) if payload.as_table().is_some())
        {
            return Ok(None);
        }
        // Obtain a rooted public Value through a protected native rethrow.
        // The callback borrows the error only within this scope, so neither
        // the payload nor a function retains a strong cycle back to the VM.
        self.lua.scope(|scope| {
            let raise = scope.create_function(&self.lua, |_, (): ()| -> Result<Value> {
                Err(error.clone())
            })?;
            let values = self
                .calls
                .raw_get::<_, LuaFunction>("base_pcall")?
                .call::<_, MultiValue>(raise)?;
            let Some(Value::Table(table)) = values.get(1) else {
                return Ok(None);
            };
            // Redis uses getfield here: an error table's __index is visible,
            // unlike the raw-field conversion used for a normal return value.
            let message = match table.get::<_, Value>("err")? {
                Value::String(value) => Some(value),
                value @ (Value::Integer(_) | Value::Number(_)) => Some(
                    self.calls
                        .raw_get::<_, LuaFunction>("base_tostring")?
                        .call::<_, LuaString>(value)?,
                ),
                _ => None,
            };
            let mut converted = Error::from(error.clone());
            converted.message = match message {
                Some(value) => String::from_utf8_lossy(&value.as_bytes()?).into_owned(),
                None => "ERR unknown error".to_owned(),
            };
            converted.ignore_error_stats = matches!(
                table.get::<_, Value>("ignore_error_stats_update")?,
                Value::Boolean(true)
            );
            Ok(Some(converted))
        })
    }
    fn runtime_error(&self, error: LuaError) -> Error {
        // Lua 5.1 treats numbers as strings when extracting a thrown error,
        // using its own numeric formatting. Keep the public error rooted until
        // that conversion is complete, including any collection it performs.
        let number = if let omnilua::LuaError::Runtime(payload) = error.kind() {
            let field = payload
                .as_table()
                .map_or(*payload, |table| table.get_str_bytes(b"err"));
            field
                .as_int()
                .map(Value::Integer)
                .or_else(|| field.as_float().map(Value::Number))
        } else {
            None
        };
        let message = number.and_then(|value| {
            self.calls
                .raw_get::<_, LuaFunction>("base_tostring")
                .and_then(|format| format.call::<_, LuaString>(value))
                .and_then(|value| value.as_bytes())
                .ok()
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        });
        let mut converted = Error::from(error);
        if let Some(message) = message {
            converted.message = message;
        }
        converted
    }
    fn invoke_inner(
        &self,
        function: &Function,
        (source_keys, argv): (&[&[u8]], &[&[u8]]),
        db: &impl Engine,
        mode: Mode<'_, '_>,
        missing: &std::cell::RefCell<Option<Vec<u8>>>,
        caught: &mut Option<Error>,
    ) -> Result<Vec<u8>> {
        let function = self.functions.borrow()[*function].clone();
        let Mode {
            readonly,
            flags,
            admission,
            client,
            function: is_function,
            context,
        } = mode;
        let lua = &self.lua;
        api::eval_mode(lua, &self.api, is_function)?;
        let sequence = |values: &[&[u8]]| -> Result<Table> {
            let table = lua.create_table()?;
            for (index, value) in values.iter().enumerate() {
                table.raw_set(index + 1, lua.create_string(value)?)?;
            }
            Ok(table)
        };
        let keys = sequence(source_keys)?;
        let args = sequence(argv)?;
        if !is_function {
            self.base.raw_set("KEYS", keys.clone())?;
            self.base.raw_set("ARGV", args.clone())?;
        }
        let inner = Cell::new(RespVersion::Resp2);
        #[cfg(feature = "replication")]
        let propagation = Cell::new(3u8);
        let selected = Cell::new(context.map_or(0, |context| context.database.0));
        #[cfg(feature = "cluster")]
        let script_slot = Cell::new(
            context
                .filter(|context| context.cluster)
                .and_then(|_| source_keys.first())
                .map(|key| crate::hash_slot::slot(key)),
        );
        let fieldsets = std::cell::RefCell::new(crate::himport::Fieldsets::default());
        lua.scope(|scope| {
            #[cfg(feature = "cluster")]
            if let Some(routing) = context.and_then(|context| context.routing) {
                scope.set_execution_callback(lua, || {
                    routing.routes.service(routing, |key, at| {
                        db.routing_entry(key, at, |entry| entry.is_some())
                    });
                    Ok(())
                })?;
            }
            self.calls.raw_set(
                "setresp",
                scope.create_function(lua, |_, version: i64| {
                    inner.set(match version {
                        2 => RespVersion::Resp2,
                        3 => RespVersion::Resp3,
                        _ => return Err(lua_error("RESP version must be 2 or 3")),
                    });
                    Ok(())
                })?,
            )?;
            self.calls.raw_set(
                "set_repl",
                scope.create_function(lua, |lua, args: MultiValue| {
                    let flags = api::replication_flags(lua, args)?;
                    #[cfg(feature = "replication")]
                    propagation.set(flags);
                    #[cfg(not(feature = "replication"))]
                    let _ = flags;
                    Ok(())
                })?,
            )?;
            #[cfg(feature = "replication")]
            let propagation = &propagation;
            let inner = &inner;
            let selected = &selected;
            let fieldsets = &fieldsets;
            #[cfg(feature = "cluster")]
            let script_slot = &script_slot;
            for protected in [false, true] {
                self.calls.raw_set(
                    if protected { "pcall" } else { "call" },
                    scope.create_function(lua, move |lua, args: MultiValue| {
                        let (data, spans) = api::arguments(lua, args)?;
                        #[cfg(feature = "replication")]
                        let _propagation =
                            crate::replication::effects::Propagation::enter(propagation.get());
                        let args = Args::from_spans(&data, &spans);
                        self.running.check()?;
                        let access = crate::commands::script_access(args, readonly);
                        let valid_arity =
                            crate::commands::acl_metadata(args).is_none_or(|(_, row)| {
                                let arity = row[1].as_i64().expect("command arity");
                                args.len() >= arity.unsigned_abs() as usize
                                    && (arity < 0 || args.len() == arity as usize)
                            });
                        let mut reply = Vec::new();
                        let mut rejected = true;
                        #[cfg(feature = "replication")]
                        let stale = admission.stale
                            && !crate::replication::follower::command_allows_stale(args);
                        #[cfg(not(feature = "replication"))]
                        let stale = false;
                        #[cfg(feature = "replication")]
                        let replica_write = admission.replica && access == Ok(true);
                        #[cfg(not(feature = "replication"))]
                        let replica_write = false;
                        if !valid_arity {
                            resp::error(
                                &mut reply,
                                "-ERR Wrong number of args calling Redis command from script",
                            );
                        } else if stale {
                            resp::error(
                                &mut reply,
                                "-ERR Can not execute the command on a stale replica",
                            );
                        } else if let Err(error) = access {
                            resp::error(&mut reply, error);
                        } else if !crate::acl::current_check(args, &mut reply) {
                        } else if replica_write {
                            resp::error(
                                &mut reply,
                                "-READONLY You can't write against a read only replica.",
                            );
                        } else if admission.oom
                            && !flags.allow_oom()
                            && !self.running.wrote()
                            && crate::memory_controls::deny_oom(args)
                        {
                            resp::error(
                                &mut reply,
                                "-OOM command not allowed when used memory > 'maxmemory'.",
                            );
                        } else if {
                            #[cfg(feature = "cluster")]
                            {
                                !flags
                                    .route(args, context, admission, script_slot, db, &mut reply)
                                    .map_err(|error| lua_error(error.to_string()))?
                            }
                            #[cfg(not(feature = "cluster"))]
                            {
                                false
                            }
                        } {
                        } else {
                            rejected = false;
                            if access == Ok(true) {
                                self.running.write()?;
                            }
                            let result = if let Some(context) = context {
                                if args.at(0).eq_ignore_ascii_case(b"SELECT") {
                                    if args.len() != 2 {
                                        resp::wrong_arity(&mut reply, b"SELECT");
                                    } else {
                                        let result = if context.cluster {
                                            crate::hash_slot::select_database(args.at(1))
                                                .map(|()| 0)
                                        } else {
                                            context.databases.select(args.at(1))
                                        };
                                        match result {
                                            Ok(id) => {
                                                selected.set(id);
                                                reply.extend_from_slice(resp::OK);
                                            }
                                            Err(error) => resp::error(&mut reply, error),
                                        }
                                    }
                                    Ok(false)
                                } else {
                                    let database =
                                        crate::database::Database::new(db, selected.get())
                                            .with_waiters(context.waiters);
                                    if crate::transfer::run(
                                        db,
                                        selected.get(),
                                        args,
                                        &mut reply,
                                        context.waiters,
                                    )
                                    .map_err(|error| lua_error(error.to_string()))?
                                        || fieldsets
                                            .borrow_mut()
                                            .execute(&database, args, &mut reply)
                                            .map_err(|error| lua_error(error.to_string()))?
                                        || context
                                            .search
                                            .run(
                                                db,
                                                nazo_state::DatabaseId(selected.get()),
                                                args,
                                                inner.get(),
                                                &mut reply,
                                            )
                                            .map_err(|error| lua_error(error.to_string()))?
                                    {
                                        Ok(false)
                                    } else {
                                        execute_version(&database, args, &mut reply, inner.get())
                                    }
                                }
                            } else {
                                if fieldsets
                                    .borrow_mut()
                                    .execute(db, args, &mut reply)
                                    .map_err(|error| lua_error(error.to_string()))?
                                {
                                    Ok(false)
                                } else {
                                    execute_version(db, args, &mut reply, inner.get())
                                }
                            };
                            if let Err(e) = result {
                                if let Some(key) = e.get_ref().and_then(|e| {
                                    e.downcast_ref::<crate::pipeline::UndeclaredKey>()
                                }) {
                                    missing.borrow_mut().get_or_insert_with(|| key.0.clone());
                                }
                                return Err(lua_error(e.to_string()));
                            }
                        }
                        if rejected {
                            crate::diagnostics::rejected(args, &reply);
                        }
                        if reply.starts_with(b"-ERR unknown command '") {
                            reply = b"-ERR Unknown Redis command called from script\r\n".to_vec();
                        }
                        if reply.starts_with(b"-ERR wrong number of arguments") {
                            reply =
                                b"-ERR Wrong number of args calling Redis command from script\r\n"
                                    .to_vec();
                        }
                        let (frame, _) = resp_codec::decode(&reply, inner.get(), Limits::default())
                            .map_err(|error| lua_error(error.to_string()))?
                            .ok_or_else(|| lua_error("incomplete command reply"))?;
                        if let Frame::Error(message) | Frame::BulkError(message) = frame {
                            let failure = command_error(lua, message, true)?;
                            if protected {
                                return Ok(failure);
                            }
                            return self
                                .base
                                .raw_get::<_, LuaFunction>("error")?
                                .call::<_, Value>((failure, 0));
                        }
                        from_reply(lua, frame, inner.get())
                    })?,
                )?;
            }
            let value = if is_function {
                function.call::<_, Value>((keys, args))
            } else {
                function.call::<_, Value>(())
            };
            let value = match value {
                Ok(value) => value,
                Err(error) => {
                    // Resolve metamethods while the invocation's Redis
                    // callbacks and borrowed engine remain in scope.
                    *caught = self.table_error(&error)?;
                    return Err(error);
                }
            };
            self.running.check()?;
            let mut out = BudgetBuffer::new();
            to_reply(value, client, inner.get(), 0, &mut out)?;
            Ok(out.into_vec())
        })
    }

    pub(super) fn library(&self, source: &[u8]) -> VmResult<Vec<Registration>> {
        self.running.begin_load();
        let result = self
            .lua
            .with_memory_budget(|| self.library_inner(source))
            .map_err(Into::into);
        self.running.finish_load();
        self.sandbox.reset();
        result
    }
    fn library_inner(&self, source: &[u8]) -> Result<Vec<Registration>> {
        let mut result = Vec::new();
        self.lua.scope(|scope| {
            self.api.raw_set("register_function", scope.create_function_mut(&self.lua, |_, args: MultiValue| {
                let (name, callback, description, flags) = match args.as_slice() {
                    [Value::String(s), Value::Function(f)] => (s.clone(), f.clone(), None, Vec::new()),
                    [Value::Table(t)] => (
                        t.get::<_, LuaString>("function_name")?, t.get::<_, LuaFunction>("callback")?,
                        t.get::<_, Option<String>>("description")?, t.get::<_, Option<Vec<String>>>("flags")?.unwrap_or_default(),
                    ),
                    _ => return Err(lua_error("Invalid arguments to redis.register_function")),
                };
                let name = name.as_bytes()?;
                if name.is_empty() || !name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_') {
                    return Err(lua_error("Library names and function names can only contain letters, numbers, or underscores(_)."));
                }
                if super::Flags::function(&flags).is_none() {
                    return Err(lua_error("unknown function flag"));
                }
                let mut functions = self.functions.borrow_mut();
                if let Some(existing) = result.iter_mut().find(|r: &&mut Registration| r.name.eq_ignore_ascii_case(&name)) {
                    functions[existing.callback] = callback;
                    existing.name = name;
                    existing.description = description;
                    existing.flags = flags;
                } else {
                    let index = functions.len(); functions.push(callback);
                    result.push(Registration { name, callback: index, description, flags });
                }
                Ok(())
            })?)?;
            self.loading.call::<_, ()>(true)?;
            let execution = self.compiled(source, "@user_function").and_then(|chunk| chunk.call::<_, ()>(()));
            let completed = self.loading.call::<_, ()>(false);
            execution.and(completed)
        })?;
        if result.is_empty() {
            return Err(lua_error("No functions registered"));
        }
        Ok(result)
    }
}

pub(super) struct Registration {
    pub name: Vec<u8>,
    pub callback: Function,
    pub description: Option<String>,
    pub flags: Vec<String>,
}

fn tag(lua: &Lua, key: &str, value: impl omnilua::IntoLua) -> Result<Value> {
    let t = lua.create_table()?;
    t.raw_set(key, value)?;
    Ok(Value::Table(t))
}
fn command_error(lua: &Lua, message: &[u8], recorded: bool) -> Result<Value> {
    let table = lua.create_table()?;
    table.raw_set("err", lua.create_string(message)?)?;
    if recorded {
        table.raw_set("ignore_error_stats_update", true)?;
    }
    Ok(Value::Table(table))
}
fn from_reply(lua: &Lua, frame: Frame<'_>, v: RespVersion) -> Result<Value> {
    Ok(match frame {
        Frame::Simple(s) => tag(lua, "ok", lua.create_string(s)?)?,
        Frame::Error(s) | Frame::BulkError(s) => command_error(lua, s, true)?,
        Frame::Integer(n) => Value::Integer(n),
        Frame::Bulk(s) => Value::String(lua.create_string(s)?),
        Frame::Null | Frame::NullArray | Frame::NullBulk => {
            if v == RespVersion::Resp3 {
                Value::Nil
            } else {
                Value::Boolean(false)
            }
        }
        Frame::Boolean(b) => Value::Boolean(b),
        Frame::Double(n) => tag(lua, "double", n)?,
        Frame::Verbatim { format, data } => {
            let t = lua.create_table()?;
            t.raw_set("format", lua.create_string(format)?)?;
            t.raw_set("string", lua.create_string(data)?)?;
            tag(lua, "verbatim_string", t)?
        }
        Frame::BigNumber(s) => tag(lua, "big_number", lua.create_string(s)?)?,
        Frame::Array(xs) => {
            let t = lua.create_table()?;
            for (i, x) in xs.into_iter().enumerate() {
                t.raw_set(i + 1, from_reply(lua, x, v)?)?;
            }
            Value::Table(t)
        }
        Frame::Map(xs) => {
            let t = lua.create_table()?;
            for (k, x) in xs {
                t.raw_set(from_reply(lua, k, v)?, from_reply(lua, x, v)?)?;
            }
            tag(lua, "map", t)?
        }
        Frame::Set(xs) => {
            let t = lua.create_table()?;
            for x in xs {
                t.raw_set(from_reply(lua, x, v)?, true)?;
            }
            tag(lua, "set", t)?
        }
        _ => return Err(lua_error("unsupported Lua command reply")),
    })
}

fn integer(out: &mut BudgetBuffer<u8>, n: i64) {
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], b':', n));
}
fn bulk(out: &mut BudgetBuffer<u8>, value: Option<&[u8]>) {
    if let Some(value) = value {
        out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'$', value.len() as i64));
        out.extend_from_slice(value);
        out.extend_from_slice(b"\r\n");
    } else {
        out.extend_from_slice(resp::NIL);
    }
}
fn insert_header(out: &mut BudgetBuffer<u8>, at: usize, header: &[u8]) {
    let len = out.len();
    out.resize(
        len.checked_add(header.len())
            .unwrap_or_else(|| omnilua::MemoryLimit::raise()),
        0,
    );
    out.copy_within(at..len, at + header.len());
    out[at..at + header.len()].copy_from_slice(header);
}

fn line(out: &mut BudgetBuffer<u8>, prefix: u8, s: &[u8]) {
    out.push(prefix);
    out.extend(
        s.iter()
            .map(|&b| if matches!(b, b'\r' | b'\n') { b' ' } else { b }),
    );
    out.extend_from_slice(b"\r\n");
}
fn to_reply(
    value: Value,
    client: RespVersion,
    inner: RespVersion,
    depth: usize,
    out: &mut BudgetBuffer<u8>,
) -> Result<()> {
    if depth >= 64 || out.len() > resp::MAX_FRAME {
        return Err(lua_error("script result exceeds reply limits"));
    }
    match value {
        Value::String(s) => {
            bulk(out, Some(&s.as_budget_bytes()?));
        }
        Value::Integer(n) => integer(out, n),
        Value::Number(n) => integer(
            out,
            if n.is_finite() && n >= i64::MIN as f64 && n < -(i64::MIN as f64) {
                n as i64
            } else {
                i64::MIN
            },
        ),
        Value::Boolean(b) if inner == RespVersion::Resp3 && client == RespVersion::Resp3 => {
            out.extend_from_slice(if b { b"#t\r\n" } else { b"#f\r\n" })
        }
        Value::Boolean(false) if inner == RespVersion::Resp2 => {
            out.extend_from_slice(resp::nil(client))
        }
        Value::Boolean(b) => integer(out, i64::from(b)),
        Value::Table(t) => {
            if let Value::String(s) = t.raw_get("err")? {
                let ignore = matches!(
                    t.get::<_, Value>("ignore_error_stats_update")?,
                    Value::Boolean(true)
                );
                let start = out.len();
                line(out, b'-', &s.as_budget_bytes()?);
                crate::diagnostics::reply_error(&out[start..], ignore);
            } else if let Value::String(s) = t.raw_get("ok")? {
                line(out, b'+', &s.as_budget_bytes()?);
            } else if let Value::String(s) = t.raw_get("big_number")? {
                if client == RespVersion::Resp3 {
                    line(out, b'(', &s.as_budget_bytes()?);
                } else {
                    bulk(out, Some(&s.as_budget_bytes()?));
                }
            } else if let Value::Table(s) = t.raw_get("verbatim_string")? {
                let format = s.raw_get::<_, LuaString>("format")?;
                let data = s.raw_get::<_, LuaString>("string")?.as_budget_bytes()?;
                if client == RespVersion::Resp3 {
                    let format = format.as_budget_bytes()?;
                    if format.len() != 3 {
                        return Err(lua_error("verbatim reply requires a three-byte format"));
                    }
                    out.extend_from_slice(resp::numeric_line(
                        &mut [0; 24],
                        b'=',
                        (data.len() + 4) as i64,
                    ));
                    out.extend_from_slice(&format);
                    out.push(b':');
                    out.extend_from_slice(&data);
                    out.extend_from_slice(b"\r\n");
                } else {
                    bulk(out, Some(&data));
                }
            } else if let v @ (Value::Integer(_) | Value::Number(_)) = t.raw_get("double")? {
                let n = match v {
                    Value::Integer(n) => n as f64,
                    Value::Number(n) => n,
                    _ => unreachable!(),
                };
                let mut s = BudgetBuffer::new();
                write!(&mut s, "{n}").expect("writing a numeric buffer cannot fail");
                if client == RespVersion::Resp3 {
                    line(out, b',', &s);
                } else {
                    bulk(out, Some(&s));
                }
            } else if let Value::Table(map) = t.raw_get("map")? {
                let start = out.len();
                let mut n = 0;
                for pair in map.raw_pairs_iter()? {
                    let (k, x) = pair?;
                    to_reply(k, client, inner, depth + 1, out)?;
                    to_reply(x, client, inner, depth + 1, out)?;
                    n += 1;
                }
                let mut buf = [0; 24];
                let (marker, count) = if client == RespVersion::Resp3 {
                    (b'%', n)
                } else {
                    (b'*', 2 * n)
                };
                insert_header(out, start, resp::numeric_line(&mut buf, marker, count));
            } else if let Value::Table(set) = t.raw_get("set")? {
                let start = out.len();
                let mut n = 0;
                for pair in set.raw_pairs_iter()? {
                    to_reply(pair?.0, client, inner, depth + 1, out)?;
                    n += 1;
                }
                let mut buf = [0; 24];
                insert_header(
                    out,
                    start,
                    resp::numeric_line(
                        &mut buf,
                        if client == RespVersion::Resp3 {
                            b'~'
                        } else {
                            b'*'
                        },
                        n,
                    ),
                );
            } else {
                let header = out.len();
                let mut count = 0_i64;
                loop {
                    let value: Value = t.raw_get(count + 1)?;
                    if matches!(value, Value::Nil) {
                        break;
                    }
                    to_reply(value, client, inner, depth + 1, out)?;
                    count += 1;
                }
                let mut temp = [0; 24];
                insert_header(out, header, resp::numeric_line(&mut temp, b'*', count));
            }
        }
        _ => out.extend_from_slice(resp::nil(client)),
    }
    Ok(())
}

// SAFETY: this module is the sole constructor and owner of the complete VM
// graph. No Lua, Table, Function, Value, Error or GC handle leaves it: callers
// get integer function slots, owned registration metadata and encoded replies.
// The only cross-VM native captures are Send+Sync Arc<Running/Config/Random> values.
// Borrowing engine callbacks exist only in a synchronous Lua::scope; that scope
// invalidates them before returning. Internal references are exclusively local
// to the same graph. omnilua's HeapGuard and coroutine unwind TLS guards are
// call-scoped and have finished before any Vm method returns. A function
// library's existing Mutex moves and accesses this whole graph exclusively;
// Vm is deliberately not Sync or Clone. Moving/dropping an idle graph therefore
// cannot race an Rc count or retain a guard on the originating OS thread.
unsafe impl Send for Vm {}

#[cfg(unix)]
fn cpu_clock() -> Result<f64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // The OS initializes this structure in full on success.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } != 0 {
        return Err(lua_error(std::io::Error::last_os_error().to_string()));
    }
    let usage = unsafe { usage.assume_init() };
    Ok(usage.ru_utime.tv_sec as f64
        + usage.ru_stime.tv_sec as f64
        + (usage.ru_utime.tv_usec as f64 + usage.ru_stime.tv_usec as f64) * 1e-6)
}
#[cfg(windows)]
fn cpu_clock() -> Result<f64> {
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn GetProcessTimes(
            process: *mut std::ffi::c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }
    let (mut creation, mut exit, mut kernel, mut user) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    if unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return Err(lua_error(std::io::Error::last_os_error().to_string()));
    }
    let ticks = |t: FileTime| (u64::from(t.high) << 32) | u64::from(t.low);
    Ok((ticks(kernel) as f64 + ticks(user) as f64) * 1e-7)
}
#[cfg(not(any(unix, windows)))]
fn cpu_clock() -> Result<f64> {
    Err(lua_error("process CPU time is unavailable on this target"))
}

#[cfg(test)]
mod reply_budget_tests {
    use super::*;

    #[test]
    fn lua_reply_copies_are_reserved_before_encoding_and_recover() {
        let lua = Lua::new_versioned(omnilua::LuaVersion::V51);
        let input = lua.create_string(vec![b'a'; 350_000]).unwrap();
        let sandbox = lua
            .install_sandbox(omnilua::SandboxConfig {
                instruction_limit: None,
                memory_limit_bytes: Some(1024 * 1024),
                check_interval: 1000,
                remove_globals: vec![],
            })
            .unwrap();
        // A single owned read fits. Holding that copy while producing the
        // second, encoded output must not escape the same heap allowance.
        assert_eq!(input.as_budget_bytes().unwrap().len(), 350_000);
        let failure = lua
            .with_memory_budget(|| {
                let mut out = BudgetBuffer::new();
                to_reply(
                    Value::String(input.clone()),
                    RespVersion::Resp2,
                    RespVersion::Resp2,
                    0,
                    &mut out,
                )
            })
            .unwrap_err();
        assert!(matches!(failure.kind(), omnilua::LuaError::Memory));
        sandbox.reset();
        assert_eq!(lua.load("return 42").eval::<i64>().unwrap(), 42);
    }

    #[test]
    fn budgeted_collection_prefixes_preserve_wire_values() {
        let lua = Lua::new_versioned(omnilua::LuaVersion::V51);
        for (source, expected) in [
            (
                "return {1, 'x', {false, {ok='done'}}}",
                b"*3\r\n:1\r\n$1\r\nx\r\n*2\r\n$-1\r\n+done\r\n".as_slice(),
            ),
            (
                "return {map={answer=42}}",
                b"%1\r\n$6\r\nanswer\r\n:42\r\n".as_slice(),
            ),
            ("return {set={x=true}}", b"~1\r\n$1\r\nx\r\n".as_slice()),
            (
                "return {verbatim_string={format='txt',string='hello'}}",
                b"=9\r\ntxt:hello\r\n".as_slice(),
            ),
        ] {
            let value = lua.load(source).eval::<Value>().unwrap();
            let wire = lua
                .with_memory_budget(|| {
                    let mut out = BudgetBuffer::new();
                    to_reply(value, RespVersion::Resp3, RespVersion::Resp2, 0, &mut out)?;
                    Ok(out.into_vec())
                })
                .unwrap();
            // RESP3 uses the negotiated client null while Lua false keeps its
            // RESP2 meaning, so the nested array's null is RESP3 underscore.
            let expected = if source.starts_with("return {1,") {
                b"*3\r\n:1\r\n$1\r\nx\r\n*2\r\n_\r\n+done\r\n".as_slice()
            } else {
                expected
            };
            assert_eq!(wire, expected, "{source}");
        }
    }
}
