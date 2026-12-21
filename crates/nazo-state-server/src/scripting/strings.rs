//! Bounded compatibility shims for Lua 5.1 string operations.
use super::vm::invalid;
use omnilua::{Function, Lua, LuaString, Table, Value};
use std::{cell::Cell, rc::Rc};

const MAX_BYTES: usize = 256 * 1024;

#[derive(Clone)]
pub(super) struct Budget(Rc<Cell<usize>>);

impl Budget {
    pub(super) fn new() -> Self {
        Self(Rc::new(Cell::new(MAX_BYTES)))
    }

    pub(super) fn charge(&self, bytes: usize) -> Option<()> {
        self.0.set(self.0.get().checked_sub(bytes)?);
        Some(())
    }

    pub(super) fn reset(&self) {
        self.0.set(MAX_BYTES);
    }
}

pub(super) fn install(lua: &Lua) -> omnilua::Result<Budget> {
    let budget = Budget::new();
    install_existing(lua, &budget)?;
    Ok(budget)
}

pub(super) fn install_existing(lua: &Lua, budget: &Budget) -> omnilua::Result<()> {
    let remaining = budget.clone();
    let repeat = lua.create_function(
        move |lua, (value, size, count): (LuaString, usize, Value)| {
            let count = match count {
                Value::Integer(n) => n as f64,
                Value::Number(n) => n,
                _ => return Err(invalid("string.rep expects a number")),
            }
            .trunc();
            if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&count) {
                return Err(invalid("string.rep count out of range"));
            }
            if size == 0 || count <= 0.0 {
                return lua.create_string(b"");
            }
            let count = count as usize;
            let cost = size
                .checked_mul(count)
                .and_then(|output| output.checked_add(size))
                .ok_or_else(|| invalid("string.rep byte budget exceeded"))?;
            remaining
                .charge(cost)
                .ok_or_else(|| invalid("string.rep byte budget exceeded"))?;
            let bytes = value.as_bytes()?;
            lua.create_string(bytes.repeat(count))
        },
    )?;
    // Keep the native callback private. The wrapper supplies the exact byte
    // length without copying, and handles Lua's primitive numeric coercions.
    static FACTORY: super::vm::StaticChunk = super::vm::StaticChunk::new(
        br#"
        local tonumber, tostring, type, error = tonumber, tostring, type, error
        return function(repeat_bytes)
            return function(value, count)
                if type(value) == 'number' then value = tostring(value) end
                if type(value) ~= 'string' then error('string.rep expects a string') end
                if type(count) == 'string' then
                    if #count > 128 then error('string.rep count exceeds byte limit') end
                    count = tonumber(count)
                end
                return repeat_bytes(value, #value, count)
            end
        end
    "#,
    );
    let wrap = FACTORY.factory(lua)?;
    let strings: Table = lua.globals().raw_get("string")?;
    strings.raw_set("rep", wrap.call::<_, Function>(repeat)?)?;
    super::lua_format::install(lua, &strings, budget)
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/strings.rs"]
mod tests;
