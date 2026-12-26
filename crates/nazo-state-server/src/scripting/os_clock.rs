//! The sandbox exposes process CPU time only; no file, environment, or process APIs.
use super::vm::invalid;
use omnilua::Lua;

pub(super) fn install(lua: &Lua) -> omnilua::Result<()> {
    let os = lua.create_table()?;
    os.raw_set(
        "clock",
        lua.create_function(|_, ()| {
            let (user, kernel) = crate::diagnostics::process_cpu_micros()
                .ok_or_else(|| invalid("CPU clock unavailable"))?;
            Ok(user.saturating_add(kernel) as f64 / 1_000_000.0)
        })?,
    )?;
    lua.globals().raw_set("os", os)
}
