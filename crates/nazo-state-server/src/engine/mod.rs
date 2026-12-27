//! Command semantics shared by embedded sessions and TCP. Backend views own access to data.

use crate::resp::{Args, NIL, OK, bulk, error, int};
use crate::resp_codec::RespVersion;
use nazo_state::native::NativeBackend;
use nazo_state::native::{decode_string, encode_string};
use nazo_state::{Change, Codec, EntryRef, FixedClock, PersistentStore};
use std::io;
use std::time::{Duration, Instant, UNIX_EPOCH};

mod conditional;
mod contract;
mod dispatch;
mod fast;
pub(crate) mod multi_set;
mod observation;
mod persisted;
mod strings;

pub use crate::memory::Memory;
pub(crate) use contract::{
    DynEngineRef, EngineSource, ScopeEdits, arm_watches, observed_edits, scoped_edits,
};
pub use contract::{Engine, LiveRowVisitor, ReadReply, clock};
pub use dispatch::execute_version;
pub(crate) use dispatch::{
    command_word, execute_core_reply, execute_native_unified, execute_observed,
};
pub(crate) use fast::{FAST_CMD_COUNT, FAST_CMD_IDS, FastCmd, fast_cmd};
pub(crate) use observation::observe;
pub(crate) use persisted::{Persisted, PersistedView};
#[cfg(test)]
use strings::INTEGER;
use strings::{
    SYNTAX, SetOptions, counter, exists, expire, expiry_error, getex, is, matches_time, number,
    set_options, store, with_read_keys,
};
pub(crate) use strings::{WRONGTYPE, deadline, string_bulk};

#[cfg(test)]
use dispatch::execute;
#[cfg(test)]
#[path = "../../tests/unit/engine.rs"]
mod tests;

#[cfg(feature = "disk")]
mod disk;
#[cfg(feature = "disk")]
pub(crate) use disk::Disk;
