//! Optional Lua VM boundary. The host callback is scoped to one invocation.
use crate::resp_codec::RespVersion;
use omnilua::{Error, Function, Lua, LuaError, LuaVersion, SandboxConfig, Value, Variadic};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, OnceLock, Weak},
};

pub(super) const MAX_SOURCE: usize = 32 * 1024;
const MAX_COMMANDS: usize = 256;
const SETRESP: &str = "nazo:redis:setresp";
pub(super) const MAX_ARGUMENTS: usize = 128;
pub(super) const VM_MEMORY: usize = 4 * 1024 * 1024;
pub(crate) use crate::resp::MAX_BULK as MAX_BYTES;

/// Trusted source shipped in the server binary. Cache only compiled bytes;
/// closures, globals and budgets are always bound to the calling VM.
pub(super) struct StaticChunk {
    source: &'static [u8],
    code: OnceLock<Vec<u8>>,
}

impl StaticChunk {
    pub(super) const fn new(source: &'static [u8]) -> Self {
        Self {
            source,
            code: OnceLock::new(),
        }
    }

    pub(super) fn factory(&self, lua: &Lua) -> omnilua::Result<Function> {
        if let Some(code) = self.code.get()
            && let Ok(make) = lua.load(code).eval()
        {
            return Ok(make);
        }
        let chunk = lua.load(self.source).into_function()?;
        if self.code.get().is_none()
            && let Ok(code) = chunk.dump(false)
        {
            let _ = self.code.set(code);
        }
        chunk.call(())
    }
}

pub(super) struct Script {
    pub(super) policy: Policy,
    lua: Lua,
    interrupt: HookSlot,
    function: Function,
    budgets: Budgets,
    sandbox: omnilua::Sandbox,
    owner: Option<Weak<()>>,
    source: Vec<u8>,
    reusable: Cell<bool>,
}

pub(super) struct Budgets {
    pub(super) json: super::cjson::JsonBudget,
    msgpack: super::msgpack::Budget,
    pub(super) strings: super::strings::Budget,
}

impl Budgets {
    pub(super) fn install(lua: &Lua, strings: super::strings::Budget) -> omnilua::Result<Self> {
        Ok(Self {
            json: super::cjson::install(lua)?,
            msgpack: super::msgpack::install(lua)?,
            strings,
        })
    }

    pub(super) fn reset(&self) {
        self.json.reset();
        self.msgpack.reset();
        self.strings.reset();
    }
}

pub(super) fn install_table_and_string_libraries(
    lua: &Lua,
    budget: &super::strings::Budget,
) -> omnilua::Result<()> {
    super::tables::install(lua, budget)?;
    super::utf8::install(lua, budget)?;
    super::packing::install(lua, budget)?;
    super::patterns::install(lua, budget)
}

pub(super) fn install_runtime_libraries(
    lua: &Lua,
    budget: &super::strings::Budget,
    private: Option<omnilua::Table>,
) -> omnilua::Result<()> {
    super::loaders::install(lua, budget, private)?;
    super::coroutines::install(lua)?;
    super::os_clock::install(lua)
}

pub(super) fn call_with_traceback(
    lua: &Lua,
    call: impl FnOnce() -> omnilua::Result<Value>,
) -> omnilua::Result<Value> {
    lua.set_capture_tracebacks(true);
    let result = call();
    lua.set_capture_tracebacks(false);
    result
}

thread_local! {
    // One optional guest per worker. Only complete fixed-call proofs may
    // reuse this VM, and never across service instances.
    static DIRECT_VM: RefCell<Option<Script>> = const { RefCell::new(None) };
}

pub(super) fn invalid(reason: &str) -> Error {
    LuaError::runtime(format_args!("{reason}")).into()
}

/// Redis API compatibility level, not the Nazo-State release number.
pub(super) fn version_fields(redis: &omnilua::Table) -> omnilua::Result<()> {
    redis.raw_set("REDIS_VERSION", "8.12.0")?;
    redis.raw_set("REDIS_VERSION_NUM", 0x0008_0c00)
}

pub(super) type HookSlot = Rc<RefCell<Option<Arc<super::interrupt::Turn>>>>;

pub(super) fn bootstrap_interrupt() -> omnilua::Result<(Lua, omnilua::Sandbox, HookSlot)> {
    let interrupt = Rc::new(RefCell::new(None::<Arc<super::interrupt::Turn>>));
    let slot = interrupt.clone();
    let debugger = super::ldb::current();
    let mut runtime =
        omnilua::LuaRuntime::with_hooks_versioned(Default::default(), LuaVersion::V55)?;
    super::coroutines::prepare(runtime.state_mut(), &interrupt)?;
    install_hook(runtime.state_mut(), slot, debugger);
    let (lua, sandbox) = configure(runtime.into_lua())?;
    Ok((lua, sandbox, interrupt))
}

pub(super) fn install_hook(
    state: &mut lua_vm::state::LuaState,
    slot: HookSlot,
    debugger: Option<Rc<super::ldb::Driver>>,
) {
    if debugger.is_some() {
        state.set_hook_mask(state.hook_mask() | 1 << 2);
    }
    state.set_hook(Some(Box::new(move |state, event| {
        if slot.borrow().as_ref().is_some_and(|turn| turn.cancelled())
            || debugger.as_ref().is_some_and(|driver| {
                driver.aborted()
                    || (event.event == 2
                        && !driver.pause(
                            event.currentline,
                            |request| super::ldb::inspect_running(state, request),
                            || slot.borrow().as_ref().is_some_and(|turn| turn.cancelled()),
                        ))
            })
        {
            let _ = state.sandbox_charge(u64::MAX);
        }
    })));
}

fn configure(lua: Lua) -> omnilua::Result<(Lua, omnilua::Sandbox)> {
    super::tables::retain(&lua)?;
    super::utf8::retain(&lua)?;
    let mut limits = SandboxConfig::strict();
    limits.instruction_limit = Some(100_000);
    limits.memory_limit_bytes = Some(VM_MEMORY);
    limits.check_interval = 128;
    // Do not expose libraries that can perform unmetered host work.
    limits.remove_globals.extend(
        [
            b"table".as_slice(),
            b"coroutine",
            b"utf8",
            b"getfenv",
            b"setfenv",
            b"newproxy",
            b"print",
        ]
        .into_iter()
        .map(<[u8]>::to_vec),
    );
    // String method syntax can retain the original library via its
    // metatable; clear that library before removing the global.
    super::coroutines::retain(&lua)?;
    let strings: omnilua::Table = lua.globals().raw_get("string")?;
    super::loaders::retain(&lua, &strings)?;
    super::strings::retain(&lua, &strings)?;
    super::packing::retain(&lua, &strings)?;
    super::patterns::retain(&lua, &strings)?;
    super::lua_format::retain(&lua, &strings)?;
    for name in [
        "rep", "gsub", "gmatch", "find", "match", "format", "dump", "pack", "unpack", "packsize",
    ] {
        strings.raw_set(name, Value::Nil)?;
    }
    let sandbox = lua.install_sandbox(limits)?;
    super::random::install(&lua)?;
    static FACTORY: StaticChunk = StaticChunk::new(
        br#"
        local tonumber, type, select, error = tonumber, type, select, error
        return function(set)
            return function(...)
                if select('#', ...) ~= 1 then error('redis.setresp() requires one argument.') end
                local value = ...
                if type(value) == 'string' and #value > 128 then
                    error('RESP version must be 2 or 3.')
                end
                value = tonumber(value)
                if not value or not (value >= 2 and value < 4) then
                    error('RESP version must be 2 or 3.')
                end
                return set(value < 3 and 2 or 3)
            end
        end
    "#,
    );
    let setup = FACTORY.factory(&lua)?;
    lua.set_named_registry_value(SETRESP, setup)?;
    Ok((lua, sandbox))
}

#[derive(Clone, Copy, Default)]
pub(super) struct Policy {
    pub(super) declared: bool,
    pub(super) no_writes: bool,
    pub(super) no_cluster: bool,
    pub(super) allow_oom: bool,
    pub(super) allow_stale: bool,
    pub(super) allow_cross_slot: bool,
    pub(super) global_scope: bool,
}

impl Policy {
    pub(super) fn set_flag(&mut self, flag: &[u8]) -> bool {
        match flag {
            b"global-scope" => self.global_scope = true,
            b"no-writes" => self.no_writes = true,
            b"no-cluster" => self.no_cluster = true,
            b"allow-oom" => self.allow_oom = true,
            b"allow-stale" => self.allow_stale = true,
            b"allow-cross-slot-keys" => self.allow_cross_slot = true,
            _ => return false,
        }
        true
    }

    pub(super) fn cluster_rejection(self, in_cluster: bool) -> Option<&'static str> {
        if !in_cluster {
            return None;
        }
        if self.no_cluster {
            return Some("Can not run script on cluster, 'no-cluster' flag is set.");
        }
        None
    }

    pub(super) fn denies_oom(self) -> bool {
        self.declared && !self.no_writes && !self.allow_oom
    }

    pub(super) fn split(source: &[u8]) -> omnilua::Result<(Self, &[u8])> {
        if !source.starts_with(b"#!") {
            return Ok((Self::default(), source));
        }
        let newline = source
            .iter()
            .position(|&byte| byte == b'\n')
            .ok_or_else(|| invalid("Invalid script shebang"))?;
        let header = source[..newline]
            .strip_suffix(b"\r")
            .unwrap_or(&source[..newline]);
        if header.contains(&0) || header.contains(&b'\r') {
            return Err(invalid("Invalid symbols in script shebang"));
        }
        let mut tokens = header
            .split(|b| b.is_ascii_whitespace())
            .filter(|v| !v.is_empty());
        if tokens.next() != Some(b"#!lua".as_slice()) {
            return Err(invalid("Unexpected engine in script shebang"));
        }
        let mut policy = Self {
            declared: true,
            ..Self::default()
        };
        for token in tokens {
            let flags = token
                .strip_prefix(b"flags=")
                .ok_or_else(|| invalid("Unknown lua shebang option"))?;
            if flags.is_empty() {
                continue;
            }
            for flag in flags.split(|&byte| byte == b',') {
                if !policy.set_flag(flag) {
                    return Err(invalid("Unsupported script flag"));
                }
            }
        }
        // Keep the newline so script errors and debugger locations have the
        // same line numbers as the original text (which stays in the cache).
        Ok((policy, &source[newline..]))
    }
}

pub(super) fn argument_bytes<'a>(mut values: impl Iterator<Item = &'a [u8]>) -> Option<usize> {
    values.try_fold(0usize, |sum, value| {
        sum.checked_add(value.len())
            .filter(|&total| total <= MAX_BYTES)
    })
}

pub(super) fn argument_table(
    lua: &Lua,
    values: &[impl AsRef<[u8]>],
) -> omnilua::Result<omnilua::Table> {
    let table = lua.create_table()?;
    for (index, value) in values.iter().enumerate() {
        table.raw_set(index + 1, lua.create_string(value.as_ref())?)?;
    }
    Ok(table)
}

fn set_arguments(lua: &Lua, keys: &[&[u8]], args: &[&[u8]]) -> omnilua::Result<()> {
    let globals = lua.globals();
    globals.raw_set("KEYS", argument_table(lua, keys)?)?;
    globals.raw_set("ARGV", argument_table(lua, args)?)
}

impl Script {
    pub(super) fn compile(source: &[u8], keys: &[&[u8]], args: &[&[u8]]) -> omnilua::Result<Self> {
        Self::compile_for(source, keys, args, false, None)
    }

    /// A caller-proved whole-script direct call cannot access these
    /// libraries. Keep the same isolated VM, budgets, compilation and
    /// command execution; defer only guest libraries proven unreachable.
    pub(super) fn compile_for(
        source: &[u8],
        keys: &[&[u8]],
        args: &[&[u8]],
        direct_call: bool,
        owner: Option<&Arc<()>>,
    ) -> omnilua::Result<Self> {
        if source.len() > MAX_SOURCE || source.starts_with(b"\x1b") {
            return Err(invalid("invalid script source"));
        }
        let (policy, source) = Policy::split(source)?;
        if source.starts_with(b"\x1b") {
            return Err(invalid("invalid script source"));
        }
        if keys.len().saturating_add(args.len()) > MAX_ARGUMENTS {
            return Err(invalid("too many script arguments"));
        }
        let bytes = argument_bytes(keys.iter().chain(args).copied())
            .ok_or_else(|| invalid("script arguments exceed byte limit"))?;
        let cache_owner = owner.filter(|_| bytes <= 16 * 1024).map(Arc::downgrade);
        if let Some(owner) = &cache_owner
            && let Some(mut script) = DIRECT_VM.with(|entry| entry.borrow_mut().take())
            && script.owner.as_ref().is_some_and(|old| old.ptr_eq(owner))
        {
            script.sandbox.reset();
            script.reusable.set(false);
            set_arguments(&script.lua, keys, args)?;
            if script.source != source {
                script.function = script
                    .lua
                    .load(source)
                    .set_name("@user_script")
                    .into_function()?;
                script.source.clear();
                script.source.extend_from_slice(source);
            }
            return Ok(script);
        }
        let (lua, sandbox, interrupt) = bootstrap_interrupt()?;
        let string_budget = super::strings::install(&lua)?;
        super::logging::prepare(&lua, &string_budget)?;
        if !direct_call {
            install_table_and_string_libraries(&lua, &string_budget)?;
        }
        super::lua_struct::install(&lua, &string_budget)?;
        if !direct_call {
            super::bit::install(&lua)?;
            install_runtime_libraries(&lua, &string_budget, None)?;
        }
        let budgets = Budgets::install(&lua, string_budget)?;
        set_arguments(&lua, keys, args)?;
        let function = lua.load(source).set_name("@user_script").into_function()?;
        Ok(Self {
            policy,
            lua,
            interrupt,
            function,
            budgets,
            sandbox,
            owner: cache_owner,
            source: if direct_call {
                source.to_vec()
            } else {
                Vec::new()
            },
            reusable: Cell::new(false),
        })
    }

    pub(super) fn mark_reusable(&self) {
        self.reusable.set(self.owner.is_some());
    }

    pub(super) fn recycle(self) {
        if !self.reusable.get() {
            return;
        }
        // Drop all guest argument and scoped host references. No guest code
        // ran other than a proven direct call, so its globals cannot mutate.
        let globals = self.lua.globals();
        for name in ["KEYS", "ARGV", "redis"] {
            if globals.raw_set(name, Value::Nil).is_err() {
                return;
            }
        }
        // Do not retain a VM whose live/garbage heap has become large.
        if !self.lua.gc().count().is_ok_and(|kb| kb <= 512.0) {
            return;
        }
        DIRECT_VM.with(|entry| entry.replace(Some(self)));
    }

    pub(super) fn run_controlled<T>(
        &self,
        turn: &Arc<super::interrupt::Turn>,
        json_config: super::cjson::Config,
        mut call: impl FnMut(&Lua, &[Vec<u8>], RespVersion) -> omnilua::Result<Value>,
        finish: impl FnOnce(Value, RespVersion) -> omnilua::Result<T>,
    ) -> omnilua::Result<T> {
        self.budgets.json.bind_config(json_config);
        self.budgets.reset();
        let redis = self.lua.create_table()?;
        version_fields(&redis)?;
        super::logging::expose(&self.lua, &redis)?;
        // Redis 8.12 always propagates effects; this deprecated EVAL-only
        // API reports success without changing the commit or WAL policy.
        redis.raw_set(
            "replicate_commands",
            self.lua.create_function(|_, _: Variadic<Value>| Ok(true))?,
        )?;
        self.lua.globals().raw_set("redis", redis.clone())?;
        self.interrupt.replace(Some(turn.clone()));
        let result = run_with_hooks(
            &self.lua,
            redis,
            |lua, args, inner| call(lua, &args, inner),
            |args| check_command_acl(&args).map_err(invalid),
            |lua| {
                if super::ldb::current().is_some_and(|driver| {
                    !driver.entry(
                        |request| super::ldb::inspect_entry(lua, request),
                        || turn.cancelled(),
                    )
                }) {
                    return Err(invalid("Lua debugging aborted"));
                }
                call_with_traceback(lua, || self.function.call(()))
            },
            finish,
        );
        self.interrupt.replace(None);
        result
    }
}

pub(super) fn run_with_hooks<T>(
    lua: &Lua,
    hooks: omnilua::Table,
    mut call: impl FnMut(&Lua, Vec<Vec<u8>>, RespVersion) -> omnilua::Result<Value>,
    acl: impl Fn(Vec<Vec<u8>>) -> omnilua::Result<bool>,
    run: impl FnOnce(&Lua) -> omnilua::Result<Value>,
    finish: impl FnOnce(Value, RespVersion) -> omnilua::Result<T>,
) -> omnilua::Result<T> {
    hooks.raw_set(
        "breakpoint",
        lua.create_function(|_, ()| {
            Ok(super::ldb::current().is_some_and(|driver| driver.breakpoint()))
        })?,
    )?;
    hooks.raw_set(
        "debug",
        lua.create_function(|_, args: Variadic<Value>| {
            if let Some(driver) = super::ldb::current() {
                driver.debug_values(args)?;
            }
            Ok(())
        })?,
    )?;
    let inner = Cell::new(RespVersion::Resp2);
    let calls = Cell::new(0usize);
    let bytes = Cell::new(0usize);
    let parse = |args: Variadic<Value>| {
        calls.set(calls.get() + 1);
        if calls.get() > MAX_COMMANDS || args.len() > MAX_ARGUMENTS {
            return Err(invalid("script command budget exceeded"));
        }
        let mut argv = Vec::with_capacity(args.len());
        for value in args.into_vec() {
            let arg = match value {
                Value::String(s) => s.as_bytes()?,
                Value::Integer(n) => n.to_string().into_bytes(),
                Value::Number(n) => n.to_string().into_bytes(),
                _ => {
                    return Err(invalid(
                        "script command arguments must be strings or numbers",
                    ));
                }
            };
            bytes.set(bytes.get().saturating_add(arg.len()));
            if bytes.get() > MAX_BYTES {
                return Err(invalid("script command arguments exceed byte budget"));
            }
            argv.push(arg);
        }
        Ok(argv)
    };
    let dispatch = |lua: &Lua, args: Variadic<Value>, protected: bool| {
        let result = parse(args).and_then(|argv| call(lua, argv, inner.get()));
        if protected && let Err(error) = result {
            let table = lua.create_table()?;
            table.raw_set("err", error.to_string())?;
            Ok(Value::Table(table))
        } else if !protected
            && let Ok(Value::Table(table)) = &result
            && let Value::String(message) = table.raw_get("err")?
        {
            let bytes = message.as_bytes()?;
            Err(invalid(&String::from_utf8_lossy(&bytes)))
        } else {
            result
        }
    };
    let dispatch = std::cell::RefCell::new(dispatch);
    lua.scope(|scope| {
        let redis = hooks;
        let dispatch = &dispatch;
        for (name, protected) in [("call", false), ("pcall", true)] {
            let hook = scope.create_function(lua, move |lua, args| {
                dispatch.borrow_mut()(lua, args, protected)
            })?;
            redis.raw_set(name, hook)?;
        }
        let acl_check = scope.create_function(lua, |_, args| acl(parse(args)?))?;
        redis.raw_set("acl_check_cmd", acl_check)?;
        let setresp = scope.create_function(lua, |_, version: i32| {
            inner.set(match version {
                2 => RespVersion::Resp2,
                3 => RespVersion::Resp3,
                _ => return Err(invalid("RESP version must be 2 or 3")),
            });
            Ok(())
        })?;
        let setup: Function = lua.named_registry_value(SETRESP)?;
        let setresp: Function = setup.call(setresp)?;
        redis.raw_set("setresp", setresp)?;
        redis.raw_set(
            "sha1hex",
            lua.create_function(|lua, value: omnilua::LuaString| {
                lua.create_string(super::cache::digest(&value.as_bytes()?))
            })?,
        )?;
        for (name, key) in [("status_reply", "ok"), ("error_reply", "err")] {
            redis.raw_set(
                name,
                lua.create_function(move |lua, args: Variadic<Value>| {
                    let args = args.into_vec();
                    let [Value::String(value)] = args.as_slice() else {
                        return super::replies::tag(
                            lua,
                            "err",
                            b"ERR wrong number or type of arguments",
                        );
                    };
                    let bytes = value.as_bytes()?;
                    if key == "ok" {
                        return super::replies::tag(lua, key, &bytes);
                    }
                    let bytes = bytes.split(|&b| b == 0).next().unwrap_or_default();
                    let bytes = bytes.strip_prefix(b"-").unwrap_or(bytes);
                    let (code, message) = bytes
                        .iter()
                        .position(|&b| b == b' ')
                        .map_or((b"ERR".as_slice(), bytes), |i| {
                            (&bytes[..i], &bytes[i + 1..])
                        });
                    let start = message
                        .iter()
                        .position(|&b| !matches!(b, b'\r' | b'\n'))
                        .unwrap_or(message.len());
                    let end = message
                        .iter()
                        .rposition(|&b| !matches!(b, b'\r' | b'\n'))
                        .map_or(start, |i| i + 1);
                    let message = &message[start..end];
                    let mut value = Vec::with_capacity(bytes.len() + 4);
                    value.extend_from_slice(code);
                    value.push(b' ');
                    value.extend_from_slice(message);
                    super::replies::tag(lua, key, &value)
                })?,
            )?;
        }
        let result = run(lua)?;
        finish(result, inner.get())
    })
}

/// Match Redis's command lookup and arity before consulting the caller's
/// ACL. Do not execute the command or use the logging authorization path.
pub(super) fn check_command_acl(argv: &[Vec<u8>]) -> Result<bool, &'static str> {
    use crate::commands::metadata::{child, named};
    use crate::resp::Args;
    let Some((name, rest)) = argv.split_first() else {
        return Err("Please specify at least one argument");
    };
    let unknown = "Invalid command passed to redis.acl_check_cmd()";
    let (_, mut command) = named(name).ok_or(unknown)?;
    if command.family
        && let Some(subcommand) = rest.first()
    {
        (_, command) = child(command, subcommand).ok_or(unknown)?;
    }
    if !command.accepts_arity(argv.len()) {
        return Err("Wrong number of args for redis.acl_check_cmd()");
    }
    let refs: Vec<_> = argv.iter().map(Vec::as_slice).collect();
    Ok(crate::acl::current_allowed(Args::Borrowed(&refs)))
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/direct_vm_cache.rs"]
pub(super) mod tests;
