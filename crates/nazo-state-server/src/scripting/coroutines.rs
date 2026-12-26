//! Lua coroutines share the existing VM budget and invocation cancellation hook.
use super::vm::{HookSlot, StaticChunk, install_hook};
use lua_types::{LuaError, value::LuaValue};
use lua_vm::{api, state::LuaState};
use omnilua::{Function, Lua, Table};
use std::{cell::RefCell, sync::Arc};

const SLOT: &[u8] = b"nazo:lua:coroutine-hook-slot";
const HOOK: &[u8] = b"nazo:lua:coroutine-hook";
const LIBRARY: &str = "nazo:lua:coroutine-library";

fn error(message: &str) -> LuaError {
    LuaError::runtime(format_args!("{message}"))
}

/// The private registry roots the same HookSlot used by the main thread.
/// No global host state, raw pointers, or second VM are needed.
pub(super) fn prepare(state: &mut LuaState, slot: &HookSlot) -> Result<(), LuaError> {
    let heap = state.global().heap.clone();
    let _heap = lua_gc::HeapGuard::push(&heap);
    let userdata = state.new_userdata(0, 0)?;
    *userdata.host_value.borrow_mut() = Some(slot.clone());
    state.push(state.registry_value());
    state.push(LuaValue::UserData(userdata));
    api::set_field(state, -2, SLOT)?;
    state.push_c_closure(inherit_hook, 0)?;
    api::set_field(state, -2, HOOK)?;
    state.pop_n(1);
    Ok(())
}

fn inherit_hook(state: &mut LuaState) -> Result<usize, LuaError> {
    let thread = api::to_thread(state, 1).ok_or_else(|| error("coroutine expected"))?;
    let LuaValue::Table(registry) = state.registry_value() else {
        return Err(error("missing Lua registry"));
    };
    let key = LuaValue::Str(state.new_string(SLOT)?);
    let LuaValue::UserData(userdata) = registry.get(&key) else {
        return Err(error("missing coroutine hook slot"));
    };
    let slot = userdata
        .host_value
        .borrow()
        .as_ref()
        .cloned()
        .and_then(|value| {
            value
                .downcast::<RefCell<Option<Arc<super::interrupt::Turn>>>>()
                .ok()
        })
        .ok_or_else(|| error("invalid coroutine hook slot"))?;
    let child = state
        .global()
        .get_thread(thread.id)
        .map(|entry| entry.state.clone())
        .ok_or_else(|| error("invalid coroutine"))?;
    let mut child = child
        .try_borrow_mut()
        .map_err(|_| error("coroutine is running"))?;
    // The VM inherits the count/line mask but not the callback. Install the
    // same cancellation/debug callback used by the main thread before resume.
    install_hook(&mut child, slot, super::ldb::current());
    Ok(0)
}

pub(super) fn retain(lua: &Lua) -> omnilua::Result<()> {
    let library: Table = lua.globals().raw_get("coroutine")?;
    lua.set_named_registry_value(LIBRARY, library)
}

pub(super) fn install(lua: &Lua) -> omnilua::Result<()> {
    let library: Table = lua.named_registry_value(LIBRARY)?;
    let hook: Function = lua.named_registry_value(HOOK)?;
    let create: Function = library.raw_get("create")?;
    let resume: Function = library.raw_get("resume")?;
    static FACTORY: StaticChunk = StaticChunk::new(
        br#"
        local error, type = error, type
        return function(rawcreate, resume, hook)
            local function create(f)
                local thread = rawcreate(f)
                hook(thread)
                return thread
            end
            local function finish(ok, ...)
                if not ok then
                    local message = ...
                    error(message, type(message) == 'string' and 2 or 0)
                end
                return ...
            end
            local function wrap(f)
                local thread = create(f)
                return function(...)
                    return finish(resume(thread, ...))
                end
            end
            return create, wrap
        end
    "#,
    );
    let (create, wrap): (Function, Function) =
        FACTORY.factory(lua)?.call((create, resume, hook))?;
    library.raw_set("create", create)?;
    library.raw_set("wrap", wrap)?;
    lua.globals().raw_set("coroutine", library)
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/coroutines.rs"]
mod tests;
