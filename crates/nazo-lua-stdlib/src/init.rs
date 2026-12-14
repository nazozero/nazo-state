//! Initialization of standard libraries for Lua.
//!
//! Opens all standard libraries via `require`-style loading and registers
//! them into the global table.
//!
//! C source: `reference/lua-5.4.7/src/linit.c`.

use crate::state_stub::{LuaState, LuaStateStubExt as _};
use lua_types::error::LuaError;

type LuaCFunction = fn(&mut LuaState) -> Result<usize, LuaError>;

static LOADED_LIBS: &[(&[u8], LuaCFunction)] = &[
    (b"_G", crate::base::open),
    #[cfg(feature = "coroutine")]
    (b"coroutine", crate::coro_lib::open_coroutine),
    (b"table", crate::table_lib::open_table),
    (b"string", crate::string_lib::luaopen_string),
    (b"math", crate::math_lib::luaopen_math),
    #[cfg(feature = "debug")]
    (b"debug", crate::debug_lib::open_debug),
];

/// Open all standard Lua libraries into `state`, registering each into the
/// global table.
///
/// Corresponds to `luaL_openlibs` in `linit.c`. The `true` argument to
/// `require_lib` means "set global": the loaded module value is assigned to
/// the global table under `name`, and the value left on the stack is then
/// discarded.
pub fn open_libs(state: &mut LuaState) -> Result<(), LuaError> {
    for &(name, func) in LOADED_LIBS {
        state.require_lib(name, func, true)?;
        state.pop_n(1);
    }
    Ok(())
}
