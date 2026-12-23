//! Shared limits for the Lua bridge and its RESP decoder.
pub(crate) const SCRIPT_VALUE_BYTES: usize = 1024 * 1024;
pub(crate) const SCRIPT_FRAME_BYTES: usize = SCRIPT_VALUE_BYTES + 64;
pub(crate) const SCRIPT_ITEMS: usize = 128;

pub(crate) const SCRIPT_COLLECTION_WORK: usize = 16_384;
