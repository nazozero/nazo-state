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
#[cfg(feature = "disk")]
mod disk;
mod dispatch;
mod fast;
pub(crate) mod multi_set;
mod observation;
mod persisted;
mod strings;

pub use crate::memory::Memory;
pub(crate) use contract::{
    DynEngineRef, EngineSource, ScopeEdits, arm_watches, epoch_millis, store_transactions,
};
pub use contract::{Engine, LiveRowVisitor, ReadReply, clock};
#[cfg(feature = "disk")]
pub(crate) use disk::Disk;
#[cfg(any(test, feature = "replication"))]
pub use dispatch::execute_version;
pub(crate) use dispatch::{
    command_word, execute_buffered, execute_core_reply, execute_native_unified, execute_observed,
};
pub(crate) use fast::{FAST_CMD_COUNT, FAST_CMD_IDS, FastCmd, fast_cmd};
pub(crate) use observation::observe;
pub(crate) use persisted::{Persisted, PersistedView};
#[cfg(test)]
use strings::INTEGER;
use strings::{
    SetOptions, counter, exists, expire, expiry_error, getex, is, number, set_options, store,
};
pub(crate) use strings::{
    WRONGTYPE, deadline, getex_change, string_bulk, string_value, with_read_keys,
};

#[cfg(test)]
use dispatch::execute;
#[cfg(test)]
#[path = "../../tests/unit/engine.rs"]
mod tests;
