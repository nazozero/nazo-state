//! Optional Lua VM boundary. The host callback is scoped to one invocation.
use omnilua::{Error, Function, Lua, LuaError, LuaVersion, SandboxConfig, Value, Variadic};

pub(super) const MAX_SOURCE: usize = 32 * 1024;
const MAX_COMMANDS: usize = 256;
pub(super) const MAX_ARGUMENTS: usize = 128;
pub(crate) const MAX_BYTES: usize = 1024 * 1024;

pub(super) struct Script {
    lua: Lua,
    function: Function,
}

pub(super) fn invalid(reason: &str) -> Error {
    LuaError::runtime(format_args!("{reason}")).into()
}

impl Script {
    pub(super) fn compile(source: &[u8], keys: &[&[u8]], args: &[&[u8]]) -> omnilua::Result<Self> {
        if source.len() > MAX_SOURCE || source.starts_with(b"\x1b") {
            return Err(invalid("invalid script source"));
        }
        if keys.len().saturating_add(args.len()) > MAX_ARGUMENTS {
            return Err(invalid("too many script arguments"));
        }
        let bytes = keys.iter().chain(args).try_fold(0usize, |sum, item| {
            sum.checked_add(item.len())
                .filter(|&total| total <= MAX_BYTES)
        });
        if bytes.is_none() {
            return Err(invalid("script arguments exceed byte limit"));
        }
        let lua = Lua::try_new_versioned(LuaVersion::V51)?;
        let mut limits = SandboxConfig::strict();
        limits.instruction_limit = Some(100_000);
        limits.memory_limit_bytes = Some(4 * MAX_BYTES);
        limits.check_interval = 128;
        // Do not expose libraries that can perform unmetered host work.
        limits.remove_globals.extend(
            [b"string".as_slice(), b"table", b"coroutine", b"utf8"]
                .into_iter()
                .map(<[u8]>::to_vec),
        );
        // String method syntax can retain the original library via its
        // metatable; clear that library before removing the global.
        let strings: omnilua::Table = lua.globals().raw_get("string")?;
        for name in [
            "rep", "gsub", "gmatch", "find", "match", "format", "dump", "pack", "unpack",
            "packsize",
        ] {
            strings.raw_set(name, Value::Nil)?;
        }
        lua.install_sandbox(limits)?;
        for (name, values) in [("KEYS", keys), ("ARGV", args)] {
            let table = lua.create_table()?;
            for (index, value) in values.iter().enumerate() {
                table.raw_set(index + 1, lua.create_string(value)?)?;
            }
            lua.globals().raw_set(name, table)?;
        }
        let function = lua.load(source).set_name("user_script").into_function()?;
        Ok(Self { lua, function })
    }

    pub(super) fn run<T>(
        &self,
        mut call: impl FnMut(&Lua, &[Vec<u8>]) -> omnilua::Result<Value>,
        finish: impl FnOnce(Value) -> omnilua::Result<T>,
    ) -> omnilua::Result<T> {
        let mut calls = 0usize;
        let mut bytes = 0usize;
        let dispatch = |lua: &Lua, args: Variadic<Value>, protected: bool| {
            let result = (|| {
                calls += 1;
                if calls > MAX_COMMANDS || args.len() > MAX_ARGUMENTS {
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
                    bytes = bytes.saturating_add(arg.len());
                    if bytes > MAX_BYTES {
                        return Err(invalid("script command arguments exceed byte budget"));
                    }
                    argv.push(arg);
                }
                call(lua, &argv)
            })();
            if protected && let Err(error) = result {
                let table = lua.create_table()?;
                table.raw_set("err", error.to_string())?;
                Ok(Value::Table(table))
            } else {
                result
            }
        };
        let dispatch = std::cell::RefCell::new(dispatch);
        self.lua.scope(|scope| {
            let redis = self.lua.create_table()?;
            let dispatch = &dispatch;
            for (name, protected) in [("call", false), ("pcall", true)] {
                let hook = scope.create_function(&self.lua, move |lua, args| {
                    dispatch.borrow_mut()(lua, args, protected)
                })?;
                redis.raw_set(name, hook)?;
            }
            self.lua.globals().raw_set("redis", redis)?;
            finish(self.function.call(())?)
        })
    }
}
