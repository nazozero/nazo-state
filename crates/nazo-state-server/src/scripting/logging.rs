//! Bounded Lua logging. I/O is never performed by a script's transaction owner.
use super::{strings::Budget, vm::invalid};
use omnilua::{Function, Lua, LuaString, Table, Variadic};
use std::{
    io::Write as _,
    sync::{OnceLock, mpsc},
};

const ROUTE: &str = "nazo:lua:log";
const LINE_LIMIT: usize = 2048;
static LOG_QUEUE: OnceLock<Option<mpsc::SyncSender<String>>> = OnceLock::new();

fn send(line: String) {
    let queue = LOG_QUEUE.get_or_init(|| {
        let (sender, receiver) = mpsc::sync_channel::<String>(64);
        std::thread::Builder::new()
            .name("nazo-lua-log".into())
            .spawn(move || {
                let mut stderr = std::io::stderr();
                for line in receiver {
                    let _ = writeln!(stderr, "{line}");
                }
            })
            .ok()
            .map(|_| sender)
    });
    if let Some(queue) = queue {
        // A blocked logger must not stall storage or retain an unbounded queue.
        let _ = queue.try_send(line);
    }
}

pub(super) fn expose(lua: &Lua, redis: &Table) -> omnilua::Result<()> {
    let hook: Function = lua.named_registry_value(ROUTE)?;
    redis.raw_set("log", hook)?;
    for (level, name) in ["LOG_DEBUG", "LOG_VERBOSE", "LOG_NOTICE", "LOG_WARNING"]
        .into_iter()
        .enumerate()
    {
        redis.raw_set(name, level)?;
    }
    Ok(())
}

pub(super) fn prepare(lua: &Lua, budget: &Budget) -> omnilua::Result<()> {
    let remaining = budget.clone();
    let enqueue = lua.create_function(
        move |_, (warning, size, values): (bool, usize, Variadic<LuaString>)| {
            remaining
                .charge(size.saturating_add(32))
                .ok_or_else(|| invalid("redis.log byte budget exceeded"))?;
            let mut payload = Vec::new();
            for item in values.iter() {
                if !payload.is_empty() && payload.len() < LINE_LIMIT {
                    payload.push(b' ');
                }
                payload.extend(
                    item.as_bytes()?
                        .into_iter()
                        .take(LINE_LIMIT - payload.len()),
                );
                if payload.len() == LINE_LIMIT {
                    break;
                }
            }
            let label = if warning { "warning" } else { "notice" };
            let message: String = String::from_utf8_lossy(&payload)
                .chars()
                .map(|ch| if ch.is_control() { ' ' } else { ch })
                .collect();
            send(format!("lua {label}: {message}"));
            Ok(())
        },
    )?;
    static FACTORY: super::vm::StaticChunk = super::vm::StaticChunk::new(br#"
        local tonumber, tostring, type, select, error, floor, ceil = tonumber, tostring, type, select, error, math.floor, math.ceil
        return function(emitter, unpack)
            return function(level, ...)
                if select('#', ...) == 0 then error('redis.log() requires two arguments or more.') end
                if type(level) == 'string' and #level > 128 then error('Invalid log level.') end
                level = tonumber(level)
                if not level then error('First argument must be a number (log level).') end
                level = level < 0 and ceil(level) or floor(level)
                if level < 0 or level > 3 or level ~= level then error('Invalid log level.') end
                if level < 2 then return end
                local n, values, size = select('#', ...), {}, 0
                if n > 127 then error('too many log arguments') end
                for i=1,n do
                    local v = select(i, ...)
                    if type(v) == 'number' then v = tostring(v) end
                    if type(v) == 'string' then
                        values[#values+1] = v
                        size = size + #v + 1
                    end
                end
                return emitter(level == 3, size, unpack(values))
            end
        end
    "#);
    let wrap = FACTORY.factory(lua)?;
    lua.set_named_registry_value(
        ROUTE,
        wrap.call::<_, Function>((enqueue, super::tables::host_unpack(lua)?))?,
    )
}
