//! Bound Lua 5.5 string library work before invoking native primitives.
use super::vm::invalid;
use omnilua::{Function, Lua, Table};
use std::{cell::Cell, rc::Rc};

const MAX_BYTES: usize = 256 * 1024;
const REP: &str = "nazo:lua:native-rep";

pub(super) fn retain(lua: &Lua, strings: &Table) -> omnilua::Result<()> {
    lua.set_named_registry_value(REP, strings.raw_get::<_, Function>("rep")?)
}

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

    pub(super) fn charge_callback(
        &self,
        lua: &Lua,
        message: &'static str,
    ) -> omnilua::Result<Function> {
        let budget = self.clone();
        lua.create_function(move |_, bytes: usize| {
            budget.charge(bytes).ok_or_else(|| invalid(message))
        })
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
    let charge = lua.create_function(move |_, (size, count, separator): (usize, i64, usize)| {
        let copies =
            usize::try_from(count).map_err(|_| invalid("string.rep count out of range"))?;
        let cost = size
            .checked_mul(copies)
            .and_then(|output| {
                separator
                    .checked_mul(copies.saturating_sub(1))
                    .and_then(|sep| output.checked_add(sep))
            })
            .and_then(|output| output.checked_add(size)?.checked_add(separator))
            .ok_or_else(|| invalid("string.rep byte budget exceeded"))?;
        remaining
            .charge(cost)
            .ok_or_else(|| invalid("string.rep byte budget exceeded"))
    })?;
    let native: Function = lua.named_registry_value(REP)?;
    // The native 5.5 primitive owns conversion and copying; the host supplies
    // only a bounded work allowance. Empty output must not traverse n copies.
    static FACTORY: super::vm::StaticChunk = super::vm::StaticChunk::new(
        br#"
        local tonumber, tostring, type, error, integer = tonumber, tostring, type, error, math.tointeger
        local function text(value)
            if type(value) == 'number' then value = tostring(value) end
            if type(value) ~= 'string' then error('string.rep expects a string', 3) end
            return value
        end
        return function(charge, repeat_bytes)
            return function(value, count, separator)
                value = text(value)
                if type(count) == 'string' then
                    if #count > 128 then error('string.rep count exceeds byte limit') end
                    count = tonumber(count)
                end
                count = integer(count)
                if count == nil then error('string.rep expects an integer count') end
                separator = separator == nil and '' or text(separator)
                if count <= 0 or #value == 0 and #separator == 0 then return '' end
                charge(#value, count, #separator)
                return repeat_bytes(value, count, separator)
            end
        end
    "#,
    );
    let wrap = FACTORY.factory(lua)?;
    let strings: Table = lua.globals().raw_get("string")?;
    strings.raw_set("rep", wrap.call::<_, Function>((charge, native))?)?;
    super::lua_format::install(lua, &strings, budget)
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/strings.rs"]
mod tests;
