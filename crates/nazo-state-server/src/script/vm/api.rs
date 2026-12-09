//! Redis scripting helpers shared by EVAL and stored functions.
use super::{
    BudgetBuffer, Lua, LuaError, LuaFunction, MultiValue, Result, Table, Value, lua_error,
};
use crate::resp::Args;

type CommandBytes = (BudgetBuffer<u8>, BudgetBuffer<(usize, usize)>);

pub(super) fn arguments(lua: &Lua, args: MultiValue) -> Result<CommandBytes> {
    if args.is_empty() {
        return Err(lua_error(
            "ERR Please specify at least one argument for this redis lib call",
        ));
    }
    if args.len() > crate::limits::MAX_COMMAND_ARGS {
        return Err(lua_error("ERR invalid number of arguments to redis.call"));
    }
    let (mut data, mut spans) = (BudgetBuffer::new(), BudgetBuffer::new());
    for arg in args {
        let start = data.len();
        let bytes = match arg {
            Value::String(value) => value.as_budget_bytes()?,
            value @ (Value::Integer(_) | Value::Number(_)) => {
                let tostring: LuaFunction = lua.globals().get("tostring")?;
                tostring
                    .call::<_, super::LuaString>(value)?
                    .as_budget_bytes()?
            }
            _ => {
                return Err(lua_error(
                    "ERR Lua redis lib command arguments must be strings or integers",
                ));
            }
        };
        if start.saturating_add(bytes.len()) > crate::resp::MAX_FRAME {
            return Err(lua_error("ERR script command too large"));
        }
        data.extend_from_slice(&bytes);
        spans.push((start, data.len()));
    }
    Ok((data, spans))
}

pub(super) fn install(lua: &Lua, api: &Table, calls: &Table) -> Result<()> {
    let forward: LuaFunction = lua
        .load("return function(current) return function(...) return current.set_repl(...) end end")
        .eval()?;
    api.raw_set("set_repl", forward.call::<_, LuaFunction>(calls.clone())?)?;
    for (name, flags) in [
        ("REPL_NONE", 0),
        ("REPL_AOF", 1),
        ("REPL_REPLICA", 2),
        ("REPL_SLAVE", 2),
        ("REPL_ALL", 3),
    ] {
        api.raw_set(name, flags)?;
    }
    api.raw_set(
        "acl_check_cmd",
        lua.create_function(|lua, args: MultiValue| {
            let (data, spans) = arguments(lua, args)?;
            let args = Args::from_spans(&data, &spans);
            let (name, row) = crate::commands::acl_metadata(args)
                .ok_or_else(|| lua_error("ERR Invalid command passed to redis.acl_check_cmd()"))?;
            // Unknown subcommands are not the container command. A missing
            // subcommand still receives the container's own arity error.
            if args.len() > 1 && !name.contains('|') {
                let prefix = format!("{name}|");
                if crate::commands::acl_commands()
                    .range(prefix.clone()..)
                    .next()
                    .is_some_and(|(child, _)| child.starts_with(&prefix))
                {
                    return Err(lua_error(
                        "ERR Invalid command passed to redis.acl_check_cmd()",
                    ));
                }
            }
            let arity = row[1].as_i64().expect("command arity");
            if args.len() < arity.unsigned_abs() as usize
                || arity > 0 && args.len() != arity as usize
            {
                return Err(lua_error(
                    "ERR Wrong number of args for redis.acl_check_cmd()",
                ));
            }
            Ok(crate::acl::current_allowed(args))
        })?,
    )?;
    Ok(())
}

pub(super) fn eval_mode(lua: &Lua, api: &Table, function: bool) -> Result<()> {
    for name in ["replicate_commands", "breakpoint", "debug"] {
        if function {
            api.raw_set(name, Value::Nil)?;
        } else {
            let callback = lua.create_function(move |_, _: MultiValue| {
                Ok(match name {
                    "replicate_commands" => MultiValue::from(vec![Value::Boolean(true)]),
                    "breakpoint" => MultiValue::from(vec![Value::Boolean(false)]),
                    _ => MultiValue::new(),
                })
            })?;
            api.raw_set(name, callback)?;
        }
    }
    Ok(())
}

pub(super) fn replication_flags(lua: &Lua, args: MultiValue) -> Result<u8> {
    if args.len() != 1 {
        return Err(lua_error("ERR redis.set_repl() requires one argument."));
    }
    let tonumber = lua.globals().get::<_, LuaFunction>("tonumber")?;
    let number = match tonumber.call::<_, Value>(args[0].clone())? {
        Value::Integer(value) => value as f64,
        Value::Number(value) => value,
        _ => 0.,
    };
    // Redis converts lua_Number to its integer flag word before validating.
    // Non-numeric values become zero; fractions truncate toward zero.
    if !number.is_finite() || !(-2147483648.0..2147483648.0).contains(&number) {
        return Err(invalid_flags());
    }
    let flags = number as i32;
    if flags & !3 != 0 {
        return Err(invalid_flags());
    }
    Ok(flags as u8)
}

fn invalid_flags() -> LuaError {
    lua_error("ERR Invalid replication flags. Use REPL_AOF, REPL_REPLICA, REPL_ALL or REPL_NONE.")
}
