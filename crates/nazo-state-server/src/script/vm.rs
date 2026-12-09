//! Each invocation gets a fresh Lua 5.1 environment. Only explicitly installed
//! globals are reachable from user code. User-provided chunks are always text.
use crate::{
    engine::{Engine, execute_version},
    resp::{self, Args},
    resp_codec::{self, Frame, Limits, RespVersion},
};
use mlua::{
    ChunkMode, Error, Function, HookTriggers, Lua, LuaOptions, LuaSerdeExt, MultiValue, Result,
    StdLib, Table, Value, VmState,
};
use std::cell::Cell;

fn lua_error(s: impl Into<String>) -> Error {
    Error::RuntimeError(s.into())
}

pub(super) struct Vm {
    lua: Lua,
    env: Table,
    api: Table,
    pub(super) running: std::sync::Arc<super::Running>,
}
pub(super) struct Mode {
    pub(super) readonly: bool,
    pub(super) client: RespVersion,
    pub(super) function: bool,
    pub(super) context: Option<super::Context>,
}

impl Vm {
    pub(super) fn new() -> Result<Self> {
        let lua = Lua::new_with(
            StdLib::TABLE | StdLib::STRING | StdLib::MATH,
            LuaOptions::default(),
        )?;
        lua.set_memory_limit(64 * 1024 * 1024)?;

        let running = std::sync::Arc::<super::Running>::default();
        let stop = running.clone();
        lua.set_hook(
            HookTriggers::new().every_nth_instruction(10_000),
            move |_, _| {
                stop.check()?;
                if stop.timed_out() {
                    Err(lua_error("script exceeded the execution limit"))
                } else {
                    Ok(VmState::Continue)
                }
            },
        )?;
        let env = lua.create_table()?;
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
            "rawequal",
            "getmetatable",
            "setmetatable",
            "math",
            "string",
            "table",
            "_VERSION",
        ] {
            base.raw_set(name, globals.raw_get::<Value>(name)?)?;
        }
        // pcall must not suppress the execution limit and immediately restart the
        // protected operation. The environment has no other protected-call entry.
        for name in ["pcall", "xpcall"] {
            let protected = globals.raw_get::<Function>(name)?;
            let stop = running.clone();
            base.raw_set(
                name,
                lua.create_function(move |_, args: MultiValue| {
                    stop.check()?;
                    let result = protected.call::<MultiValue>(args)?;
                    stop.check()?;
                    if stop.timed_out() {
                        Err(lua_error("script exceeded the execution limit"))
                    } else {
                        Ok(result)
                    }
                })?,
            )?;
        }
        // Redis uses a fixed 48-bit generator. Never seed or advance the
        // embedding application's process-global C random-number generator.
        let math = base.raw_get::<Table>("math")?;
        let seed = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0x330e));
        let state = seed.clone();
        math.raw_set(
            "randomseed",
            lua.create_function(move |_, n: i32| {
                state.store(
                    (u64::from(n as u32) << 16) | 0x330e,
                    std::sync::atomic::Ordering::Relaxed,
                );
                Ok(())
            })?,
        )?;
        math.raw_set(
            "random",
            lua.create_function(move |_, args: mlua::Variadic<i32>| {
                let x = seed
                    .load(std::sync::atomic::Ordering::Relaxed)
                    .wrapping_mul(0x5deece66d)
                    .wrapping_add(11)
                    & 0xffffffffffff;
                seed.store(x, std::sync::atomic::Ordering::Relaxed);
                let r = (((x >> 17) % 0x7fffffff) as f64) / 2147483647.0;
                match args.as_slice() {
                    [] => Ok(r),
                    [hi] if *hi >= 1 => Ok((r * f64::from(*hi)).floor() + 1.0),
                    [lo, hi] if lo <= hi => {
                        Ok((r * (f64::from(*hi) - f64::from(*lo) + 1.0)).floor() + f64::from(*lo))
                    }
                    _ => Err(lua_error("interval is empty or wrong number of arguments")),
                }
            })?,
        )?;
        let api = lua.create_table()?;
        api.raw_set(
            "sha1hex",
            lua.create_function(|_, text: mlua::String| Ok(super::digest(&text.as_bytes())))?,
        )?;
        for (name, key) in [("status_reply", "ok"), ("error_reply", "err")] {
            api.raw_set(
                name,
                lua.create_function(move |lua, text: mlua::String| {
                    let t = lua.create_table()?;
                    if key == "err" && !text.as_bytes().contains(&b' ') {
                        let mut message = b"ERR ".to_vec();
                        message.extend_from_slice(&text.as_bytes());
                        t.raw_set(key, lua.create_string(message)?)?;
                    } else {
                        t.raw_set(key, text)?;
                    }
                    Ok(t)
                })?,
            )?;
        }
        base.raw_set("redis", api.clone())?;
        let json = lua.create_table()?;
        json.raw_set(
            "decode",
            lua.create_function(|lua, bytes: mlua::String| {
                let value: serde_json::Value =
                    serde_json::from_slice(&bytes.as_bytes()).map_err(Error::external)?;
                lua.to_value(&value)
            })?,
        )?;
        json.raw_set(
            "encode",
            lua.create_function(|lua, value: Value| {
                serde_json::to_string(&lua.from_value::<serde_json::Value>(value)?)
                    .map_err(Error::external)
            })?,
        )?;
        json.raw_set("null", lua.null())?;
        base.raw_set("cjson", json)?;
        base.raw_set("_G", env.clone())?;
        let meta = lua.create_table()?;
        meta.raw_set(
            "__index",
            lua.create_function(move |_, (_, name): (Table, mlua::String)| {
                let v = base.raw_get::<Value>(name.clone())?;
                if v.is_nil() {
                    return Err(lua_error(format!(
                        "Script attempted to access nonexistent global variable '{}'",
                        name.to_string_lossy()
                    )));
                }
                Ok(v)
            })?,
        )?;
        meta.raw_set(
            "__newindex",
            lua.create_function(|_, _: MultiValue| -> Result<()> {
                Err(lua_error("Attempt to modify a readonly table"))
            })?,
        )?;
        meta.raw_set("__metatable", false)?;
        env.set_metatable(Some(meta))?;
        Ok(Self {
            lua,
            env,
            api,
            running,
        })
    }

    pub(super) fn compile(&self, source: &[u8]) -> Result<Function> {
        self.lua
            .load(source)
            .set_mode(ChunkMode::Text)
            .set_name("@user_script")
            .set_environment(self.env.clone())
            .into_function()
    }

    pub(super) fn invoke(
        &self,
        function: &Function,
        (source_keys, argv): (&[&[u8]], &[&[u8]]),
        db: &impl Engine,
        mode: Mode,
        missing: &std::cell::RefCell<Option<Vec<u8>>>,
    ) -> Result<Vec<u8>> {
        let Mode {
            readonly,
            client,
            function: is_function,
            context,
        } = mode;
        let lua = &self.lua;
        let keys = lua.create_sequence_from(
            source_keys
                .iter()
                .map(|s| lua.create_string(s))
                .collect::<Result<Vec<_>>>()?,
        )?;
        let args = lua.create_sequence_from(
            argv.iter()
                .map(|s| lua.create_string(s))
                .collect::<Result<Vec<_>>>()?,
        )?;
        if !is_function {
            self.env.raw_set("KEYS", keys.clone())?;
            self.env.raw_set("ARGV", args.clone())?;
        }
        let inner = Cell::new(RespVersion::Resp2);
        let selected = Cell::new(context.map_or(0, |context| context.database.0));
        let fieldsets = std::cell::RefCell::new(crate::himport::Fieldsets::default());
        lua.scope(|scope| {
            self.api.raw_set(
                "setresp",
                scope.create_function(|_, version: i64| {
                    inner.set(match version {
                        2 => RespVersion::Resp2,
                        3 => RespVersion::Resp3,
                        _ => return Err(lua_error("RESP version must be 2 or 3")),
                    });
                    Ok(())
                })?,
            )?;
            let inner = &inner;
            let selected = &selected;
            let fieldsets = &fieldsets;
            for protected in [false, true] {
                self.api.raw_set(
                    if protected { "pcall" } else { "call" },
                    scope.create_function(move |lua, args: MultiValue| {
                        let (mut data, mut spans) = (Vec::new(), Vec::new());
                        if args.is_empty() || args.len() > crate::limits::MAX_COMMAND_ARGS {
                            return Err(lua_error("invalid number of arguments to redis.call"));
                        }
                        for arg in args {
                            let start = data.len();
                            let bytes = lua.coerce_string(arg)?.ok_or_else(|| {
                                lua_error(
                                    "Lua redis lib command arguments must be strings or integers",
                                )
                            })?;
                            if start.saturating_add(bytes.as_bytes().len()) > resp::MAX_FRAME {
                                return Err(lua_error("script command too large"));
                            }
                            data.extend_from_slice(&bytes.as_bytes());
                            spans.push((start, data.len()));
                        }
                        let args = Args::from_spans(&data, &spans);
                        self.running.check()?;
                        let access = crate::commands::script_access(args, readonly);
                        let mut reply = Vec::new();
                        if let Err(error) = access {
                            resp::error(&mut reply, error);
                        } else if !crate::acl::current_check(args, &mut reply) {
                        } else {
                            if access == Ok(true) {
                                self.running.write()?;
                            }
                            let result = if let Some(context) = context {
                                if args.at(0).eq_ignore_ascii_case(b"SELECT") {
                                    if args.len() != 2 {
                                        resp::wrong_arity(&mut reply, b"SELECT");
                                    } else {
                                        let result = if context.cluster {
                                            crate::cluster::select_database(args.at(1)).map(|()| 0)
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
                                        crate::database::Database::new(db, selected.get());
                                    if fieldsets
                                        .borrow_mut()
                                        .execute(&database, args, &mut reply)
                                        .map_err(Error::external)?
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
                                    .map_err(Error::external)?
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
                                return Err(Error::external(e));
                            }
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
                            .map_err(Error::external)?
                            .ok_or_else(|| lua_error("incomplete command reply"))?;
                        if !protected
                            && let Frame::Error(message) | Frame::BulkError(message) = frame
                        {
                            return Err(lua_error(String::from_utf8_lossy(message)));
                        }
                        from_reply(lua, frame, inner.get())
                    })?,
                )?;
            }
            let value = if is_function {
                function.call::<Value>((keys, args))?
            } else {
                function.call::<Value>(())?
            };
            self.running.check()?;
            let mut out = Vec::new();
            to_reply(value, client, inner.get(), 0, &mut out)?;
            Ok(out)
        })
    }

    pub(super) fn library(&self, source: &[u8]) -> Result<Vec<Registration>> {
        let mut result = Vec::new();
        self.lua.scope(|scope|{
            self.api.raw_set("register_function",scope.create_function_mut(|_, args: MultiValue|{
                let (name, callback, description,flags)=match args.as_slices() {
                    ([Value::String(s),Value::Function(f)],[]) => (s.clone(),f.clone(),None,Vec::new()),
                    ([Value::Table(t)],[]) => (t.get("function_name")?,t.get("callback")?,t.get("description")?,t.get::<Option<Vec<String>>>("flags")?.unwrap_or_default()),
                    _=>return Err(lua_error("Invalid arguments to redis.register_function")),
                };
                let name=name.as_bytes().to_vec();
                if name.is_empty() || !name.iter().all(|b|b.is_ascii_alphanumeric()||*b==b'_') {return Err(lua_error("Library names and function names can only contain letters, numbers, or underscores(_)."));}
                if result.iter().any(|r:&Registration|r.name==name) {return Err(lua_error("Function already exists in the library"));}
                if flags.iter().any(|v|!matches!(v.as_str(),"no-writes"|"allow-oom"|"allow-stale"|"no-cluster"|"allow-cross-slot-keys")) {return Err(lua_error("unknown function flag"));}
                result.push(Registration{name,callback,description,flags}); Ok(())
            })?)?;
            self.compile(source)?.call::<()>(())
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

fn tag(lua: &Lua, key: &str, value: impl mlua::IntoLua) -> Result<Value> {
    let t = lua.create_table()?;
    t.raw_set(key, value)?;
    Ok(Value::Table(t))
}
fn from_reply(lua: &Lua, frame: Frame<'_>, v: RespVersion) -> Result<Value> {
    Ok(match frame {
        Frame::Simple(s) => tag(lua, "ok", lua.create_string(s)?)?,
        Frame::Error(s) | Frame::BulkError(s) => tag(lua, "err", lua.create_string(s)?)?,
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

fn line(out: &mut Vec<u8>, prefix: u8, s: &[u8]) {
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
    out: &mut Vec<u8>,
) -> Result<()> {
    if depth >= 64 || out.len() > resp::MAX_FRAME {
        return Err(lua_error("script result exceeds reply limits"));
    }
    match value {
        Value::String(s) => {
            resp::bulk(out, Some(&s.as_bytes()));
        }
        Value::Integer(n) => resp::int(out, n),
        Value::Number(n) => resp::int(out, n as i64),
        Value::Boolean(b) if inner == RespVersion::Resp3 && client == RespVersion::Resp3 => {
            out.extend_from_slice(if b { b"#t\r\n" } else { b"#f\r\n" })
        }
        Value::Boolean(false) if inner == RespVersion::Resp2 => {
            out.extend_from_slice(resp::nil(client))
        }
        Value::Boolean(b) => resp::int(out, i64::from(b)),
        Value::Table(t) => {
            if let Value::String(s) = t.raw_get("err")? {
                line(out, b'-', &s.as_bytes());
            } else if let Value::String(s) = t.raw_get("ok")? {
                line(out, b'+', &s.as_bytes());
            } else if let Value::String(s) = t.raw_get("big_number")? {
                if client == RespVersion::Resp3 {
                    line(out, b'(', &s.as_bytes());
                } else {
                    resp::bulk(out, Some(&s.as_bytes()));
                }
            } else if let Value::Table(s) = t.raw_get("verbatim_string")? {
                let format = s.raw_get::<mlua::String>("format")?;
                let data = s.raw_get::<mlua::String>("string")?;
                if client == RespVersion::Resp3 {
                    let format = format.as_bytes();
                    if format.len() != 3 {
                        return Err(lua_error("verbatim reply requires a three-byte format"));
                    }
                    out.extend_from_slice(resp::numeric_line(
                        &mut [0; 24],
                        b'=',
                        (data.as_bytes().len() + 4) as i64,
                    ));
                    out.extend_from_slice(&format);
                    out.push(b':');
                    out.extend_from_slice(&data.as_bytes());
                    out.extend_from_slice(b"\r\n");
                } else {
                    resp::bulk(out, Some(&data.as_bytes()));
                }
            } else if let v @ (Value::Integer(_) | Value::Number(_)) = t.raw_get("double")? {
                let n = match v {
                    Value::Integer(n) => n as f64,
                    Value::Number(n) => n,
                    _ => unreachable!(),
                };
                let s = n.to_string();
                if client == RespVersion::Resp3 {
                    line(out, b',', s.as_bytes());
                } else {
                    resp::bulk(out, Some(s.as_bytes()));
                }
            } else if let Value::Table(map) = t.raw_get("map")? {
                let start = out.len();
                let mut n = 0;
                for pair in map.pairs::<Value, Value>() {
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
                out.splice(
                    start..start,
                    resp::numeric_line(&mut buf, marker, count).iter().copied(),
                );
            } else if let Value::Table(set) = t.raw_get("set")? {
                let start = out.len();
                let mut n = 0;
                for pair in set.pairs::<Value, Value>() {
                    to_reply(pair?.0, client, inner, depth + 1, out)?;
                    n += 1;
                }
                let mut buf = [0; 24];
                out.splice(
                    start..start,
                    resp::numeric_line(
                        &mut buf,
                        if client == RespVersion::Resp3 {
                            b'~'
                        } else {
                            b'*'
                        },
                        n,
                    )
                    .iter()
                    .copied(),
                );
            } else {
                let header = out.len();
                let mut count = 0_i64;
                for item in t.sequence_values::<Value>() {
                    to_reply(item?, client, inner, depth + 1, out)?;
                    count += 1;
                }
                let mut temp = [0; 24];
                out.splice(
                    header..header,
                    resp::numeric_line(&mut temp, b'*', count).iter().copied(),
                );
            }
        }
        _ => out.extend_from_slice(resp::nil(client)),
    }
    Ok(())
}
