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
pub(crate) mod selection;
pub use selection::NumberValue;
#[cfg(feature = "lua")]
pub use selection::{BorrowedScores, IndexedValues, SelectionPage};
mod dispatch;
mod fast;
pub(crate) mod multi_set;
mod persisted;
mod strings;

pub use crate::memory::Memory;
#[cfg(all(feature = "lua", feature = "timeseries"))]
pub use contract::IntegerDouble;
pub(crate) use contract::{
    DynEngineRef, EngineSource, ScopeEdits, arm_watches, observed_edits, scoped_edits,
};
pub use contract::{Engine, GetExReply, LiveRowVisitor, ReadReply, clock};
#[cfg(feature = "json")]
pub use contract::{JsonAtom, JsonScalar};
#[cfg(all(feature = "lua", feature = "json"))]
pub use contract::{
    JsonDocumentItem, JsonDocumentLayout, JsonDocumentPage, JsonReadPage, JsonValues,
};
#[cfg(all(feature = "lua", feature = "search"))]
pub use contract::{SearchFields, SearchIds, SearchPageMeta};
pub use dispatch::execute_version;
#[cfg(feature = "lua")]
pub(crate) use dispatch::execute_version_with;
pub(crate) use dispatch::{
    command_word, execute_core_reply, execute_native_unified, execute_observed,
};
pub(crate) use fast::{FAST_CMD_COUNT, FAST_CMD_IDS, FastCmd, fast_cmd};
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
