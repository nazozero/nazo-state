//! Persisted function-catalog identity is independent of executable Lua support.
//! Native recovery keeps this opaque row even when the Lua capability is absent.
pub(crate) const KEY: &[u8] = b"\xffFN";

#[cfg(feature = "lua")]
pub(crate) use crate::script::library::rdb_body;

#[cfg(not(feature = "lua"))]
pub(crate) fn rdb_body(_bytes: &[u8]) -> Result<&[u8], String> {
    Err("Lua function RDB encoding requires the lua capability".into())
}
