//! Route script commands and apply shared host policies.
mod bit;
mod cache;
mod cjson;
mod coroutines;
mod eval;
mod function_commands;
mod function_vm;
mod host;
pub(crate) mod interrupt;
pub(crate) mod ldb;
mod loaders;
mod logging;
mod lua_format;
mod lua_struct;
mod msgpack;
mod os_clock;
mod packing;
mod patterns;
mod random;
mod replies;
mod scope_proof;
mod strings;
mod tables;
mod utf8;
mod vm;

use crate::{
    engine::Engine,
    resp::{self, Args},
    resp_codec::RespVersion,
    session::Waiters,
};
pub(crate) use cache::{Cache, Control, ExecCache};
pub(crate) use eval::queued_eval;
pub(super) use function_commands::{
    FunctionControl, Functions, ReadControl as FunctionRead, WriteControl as FunctionWrite,
    queued as queued_fcall,
};
pub(crate) use function_vm::validate_catalog;
pub(super) use function_vm::{CatalogExec, Invocation, Worker};
use omnilua::Error;
use std::io;
pub(crate) use vm::MAX_BYTES;
use vm::invalid;

// Bound conversion work independently of command arity. Charge at least
// one VM Value per node, including empty strings and nested arrays.
const MAX_REPLY_NODES: usize = vm::VM_MEMORY / std::mem::size_of::<omnilua::Value>();

fn resolve_control<T>(
    args: Args<'_>,
    classify: impl FnOnce(&str) -> Option<T>,
) -> Option<(T, &'static crate::commands::metadata::Metadata)> {
    let (_, row) = crate::commands::metadata::resolve(args)?;
    Some((classify(row.lookup)?, row))
}

pub(super) fn dispatch(
    db: &impl Engine,
    database: u64,
    waiters: &Waiters,
    version: RespVersion,
    a: Args<'_>,
    out: &mut Vec<u8>,
    cluster_routed: bool,
) -> io::Result<()> {
    let verb = a.at(0);
    if verb.eq_ignore_ascii_case(b"SCRIPT") {
        return waiters.scripts.dispatch(a, out);
    }

    if is_fcall(verb) || verb.eq_ignore_ascii_case(b"FUNCTION") {
        // The wire entrance already owns primary history, when active.
        #[cfg(feature = "replication")]
        let _apply = (!crate::replay::replaying()).then(|| waiters.follower.lua_apply());
        if let Some(reason) = unavailable_for_function(waiters, a, cluster_routed && database == 0)
        {
            resp::error(out, reason);
            return Ok(());
        }
        return function_commands::dispatch(db, database, waiters, version, a, out);
    }
    let eval = is_eval(verb);
    #[cfg(feature = "replication")]
    let _apply = (eval && !crate::replay::replaying()).then(|| waiters.follower.lua_apply());
    if let Some(reason) = unavailable_in(waiters, eval, eval && cluster_routed) {
        resp::error(out, reason);
        return Ok(());
    }
    eval::dispatch(db, database, waiters, version, a, out)
}

/// A query borrows the already-entered catalog and storage scope. No nested
/// acquisition and no service-path dispatch cost.
pub(super) type ScriptQuery<'a> =
    dyn for<'args> Fn(Args<'args>, RespVersion, &mut Vec<u8>) -> io::Result<bool> + 'a;

pub(crate) const SOURCE_LIMIT: usize = vm::MAX_SOURCE;

fn is_evalsha(verb: &[u8]) -> bool {
    verb.eq_ignore_ascii_case(b"EVALSHA") || verb.eq_ignore_ascii_case(b"EVALSHA_RO")
}

pub(crate) fn is_eval(verb: &[u8]) -> bool {
    verb.eq_ignore_ascii_case(b"EVAL") || verb.eq_ignore_ascii_case(b"EVAL_RO") || is_evalsha(verb)
}

pub(crate) fn is_invocation(verb: &[u8]) -> bool {
    is_eval(verb) || is_fcall(verb)
}

/// The worker still executes the same script and the same native transaction.
/// Only a provably bounded, fixed native read can avoid activating the slow
/// command epoch. A cache miss or contended cache is conservatively deferred
/// as a long operation. A digest identifies immutable source while cached.
pub(super) fn bounded_memory_eval(cache: &Cache, args: Args<'_>) -> bool {
    if !is_eval(args.at(0)) || !(3..=11).contains(&args.len()) {
        return false;
    }
    let Ok(count) = eval_key_count(args) else {
        return false;
    };
    if args.tail(3).map(<[u8]>::len).sum::<usize>() > 4096 {
        return false;
    }
    let argv = args.len() - 3 - count;
    let proof = if is_evalsha(args.at(0)) {
        cache.read_proof(args.at(1))
    } else {
        scope_proof::ReadProof::parse(args.at(1))
    };
    proof.is_some_and(|proof| proof.permits(count, argv))
}

/// Dynamic policy is inspected only when a service constraint requires it.
fn command_policy(
    db: &impl Engine,
    waiters: &Waiters,
    args: Args<'_>,
) -> io::Result<Option<vm::Policy>> {
    let verb = args.at(0);
    if !is_invocation(verb) || args.len() < 3 || eval_key_count(args).is_err() {
        return Ok(None);
    }
    if is_eval(verb) {
        let cached = if is_evalsha(verb) {
            let scripts = waiters.scripts.lock()?;
            let Some((_, entry)) = scripts.find(args.at(1)) else {
                return Ok(None);
            };
            Some(entry.source.clone())
        } else {
            None
        };
        let source = cached.as_deref().unwrap_or_else(|| args.at(1));
        if source.len() > SOURCE_LIMIT {
            return Ok(None);
        }
        return Ok(vm::Policy::split(source).ok().map(|(policy, _)| policy));
    }
    let worker = waiters.functions.worker(db)?;
    let Ok(invocation) = worker.reserve() else {
        return Ok(None);
    };
    invocation.policy(args.at(1))
}

pub(crate) fn command_denies_oom(
    db: &impl Engine,
    waiters: &Waiters,
    args: Args<'_>,
) -> io::Result<bool> {
    Ok(command_policy(db, waiters, args)?.is_some_and(vm::Policy::denies_oom))
}

#[derive(Default, Clone, Copy)]
pub(super) struct ScriptReplica {
    follower: bool,
    pub(super) stale: bool,
}
impl ScriptReplica {
    pub(super) fn capture(
        #[cfg_attr(not(feature = "replication"), allow(unused_variables))] waiters: &Waiters,
    ) -> Self {
        #[cfg(feature = "replication")]
        return Self {
            follower: waiters.follower.active(),
            stale: waiters.follower.stale(),
        };
        #[cfg(not(feature = "replication"))]
        Self::default()
    }
    fn reject(self, policy: vm::Policy, read_only: bool) -> Option<&'static str> {
        if self.stale && !policy.allow_stale {
            return Some(
                "-MASTERDOWN Link with MASTER is down and replica-serve-stale-data is set to 'no'.",
            );
        }
        if self.follower && !read_only && policy.declared {
            return Some("-READONLY You can't write against a read only replica.");
        }
        None
    }
}

#[cfg(feature = "replication")]
pub(crate) fn replica_script_rejection(
    db: &impl Engine,
    waiters: &Waiters,
    args: Args<'_>,
) -> io::Result<Option<&'static str>> {
    let role = ScriptReplica::capture(waiters);
    let verb = args.at(0);
    if !role.stale && (eval_read_only(verb) || verb.eq_ignore_ascii_case(b"FCALL_RO")) {
        return Ok(None);
    }
    let Some(policy) = command_policy(db, waiters, args)? else {
        // Let actual command preparation report NOSCRIPT, missing function,
        // invalid shebang or arity instead of masking it as a mode error.
        return Ok(None);
    };
    let read_only =
        policy.no_writes || eval_read_only(verb) || verb.eq_ignore_ascii_case(b"FCALL_RO");
    Ok(role.reject(policy, read_only))
}

fn eval_read_only(verb: &[u8]) -> bool {
    verb.eq_ignore_ascii_case(b"EVAL_RO") || verb.eq_ignore_ascii_case(b"EVALSHA_RO")
}

pub(super) fn is_fcall(verb: &[u8]) -> bool {
    verb.eq_ignore_ascii_case(b"FCALL") || verb.eq_ignore_ascii_case(b"FCALL_RO")
}

pub(super) fn unavailable_for_function(
    waiters: &Waiters,
    args: Args<'_>,
    routed: bool,
) -> Option<&'static str> {
    #[cfg(feature = "replication")]
    if crate::replay::upstream() {
        return (!FunctionControl::writes(args))
            .then_some("-ERR only function catalog writes may replicate");
    }
    if waiters.cluster_mode() && !routed {
        return Some("-ERR scripting is not supported in cluster or replay mode");
    }
    #[cfg(feature = "replication")]
    {
        let read_only = matches!(FunctionControl::parse(args), Some(FunctionControl::Read(_)))
            || args.at(0).eq_ignore_ascii_case(b"FCALL_RO");
        if !is_fcall(args.at(0))
            && waiters.follower.active()
            && (!read_only || waiters.follower.stale())
        {
            return Some(if read_only {
                crate::replication::follower::STALE_ERROR
            } else {
                "-READONLY You can't write against a read only replica."
            });
        }
        if waiters.primary.active() && !read_only && !crate::replication::effects::collecting() {
            return Some("-ERR scripting is not supported while replication is active");
        }
    }
    #[cfg(not(feature = "replication"))]
    let _ = args;
    crate::replay::replaying()
        .then_some("-ERR scripting is not supported in cluster or replay mode")
}

pub(super) fn unavailable(waiters: &Waiters) -> Option<&'static str> {
    unavailable_in(waiters, false, false)
}

fn unavailable_in(
    waiters: &Waiters,
    #[cfg_attr(not(feature = "replication"), allow(unused_variables))] standalone_eval: bool,
    routed_eval: bool,
) -> Option<&'static str> {
    if crate::replay::replaying() || (waiters.cluster_mode() && !routed_eval) {
        return Some("-ERR scripting is not supported in cluster or replay mode");
    }
    #[cfg(feature = "replication")]
    {
        if waiters.follower.active() && !standalone_eval {
            return Some("-ERR scripting is not supported while replication is active");
        }
        if waiters.primary.active()
            && !(standalone_eval && crate::replication::effects::collecting())
        {
            return Some("-ERR scripting is not supported while replication is active");
        }
    }
    None
}

/// Share the declaration between EXEC planning and invocation. A bad numkeys
/// is a command error in EXEC, not a queue-time arity error.
pub(super) fn eval_key_count(a: Args<'_>) -> Result<usize, &'static str> {
    let n = crate::commands::integer::<i64>(a.at(2))
        .map_err(|_| "-ERR value is not an integer or out of range")?;
    let n = usize::try_from(n).map_err(|_| "-ERR Number of keys can't be negative")?;
    if n > a.len().saturating_sub(3) {
        return Err("-ERR Number of keys can't be greater than number of args");
    }
    if n > nazo_state::MAX_WRITE_KEYS {
        return Err("-ERR too many script keys");
    }
    Ok(n)
}

fn script_key_count(args: Args<'_>, out: &mut Vec<u8>) -> Option<usize> {
    if args.len() < 3 {
        resp::wrong_arity(out, args.at(0));
        return None;
    }
    eval_key_count(args)
        .map_err(|reason| resp::error(out, reason))
        .ok()
}

// Preserve the VM argument order. Only the access set is sorted for binary search.
fn normalize_keys(keys: &mut Vec<&[u8]>) {
    keys.sort_unstable();
    keys.dedup();
}

pub(super) fn unavailable_for_queued_eval(
    waiters: &Waiters,
    cluster_routed: bool,
) -> Option<&'static str> {
    unavailable_in(waiters, true, cluster_routed)
}

/// One queued command borrows the function reservation made before EXEC took rows.
pub(super) struct QueuedScript<'a, 'worker> {
    pub args: Args<'a>,
    pub waiters: &'a Waiters,
    pub invocation: &'a io::Result<Option<Invocation<'worker>>>,
    pub selected: u64,
    pub cluster_routed: bool,
    pub version: RespVersion,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum KeyRejection {
    Indexed,
    #[cfg(feature = "replication")]
    ReplicationBudget,
}

impl KeyRejection {
    pub(super) fn reply(self, out: &mut Vec<u8>) {
        resp::error(out, self.wire_error());
    }

    fn wire_error(self) -> &'static str {
        match self {
            Self::Indexed => "-ERR scripts on indexed keys are not supported",
            #[cfg(feature = "replication")]
            Self::ReplicationBudget => "-ERR script effects exceed the replication batch limit",
        }
    }
}

impl std::fmt::Display for KeyRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.wire_error())
    }
}

impl std::error::Error for KeyRejection {}

fn check_queued_keys(store: &impl Engine, keys: &[&[u8]], out: &mut Vec<u8>) -> bool {
    // Without search, consult the catalog visible in this transaction's overlay.
    if !cfg!(feature = "search") && !keys.is_empty() && store.opaque_search_catalog() {
        KeyRejection::Indexed.reply(out);
        return false;
    }
    true
}

fn script_error(out: &mut Vec<u8>, error: &Error) {
    replies::line(out, b"-ERR ", error.to_string().as_bytes());
}

/// Only uncaught errors acquire a script identity and a user-code line.
/// Protected Lua errors retain their original messages.
fn runtime_error_message(error: &Error, chunk: &str, identity: &[u8]) -> String {
    use std::fmt::Write;
    let raw = error.to_string();
    let source_line = |text: &str| {
        text.lines().find_map(|line| {
            let (_, after) = line.split_once(chunk)?;
            let after = after.strip_prefix(':')?;
            let (digits, _) = after.split_once(':')?;
            digits.parse::<u32>().ok()
        })
    };
    let line = error
        .traceback_lossy()
        .as_deref()
        .and_then(source_line)
        .or_else(|| source_line(&raw));
    let mut message = if error_code(&raw) {
        raw
    } else {
        format!("ERR {raw}")
    };
    if let Some(line) = line {
        let identity = String::from_utf8_lossy(identity);
        let _ = write!(message, " script: {identity}, on @{chunk}:{line}.");
    }
    message
}

fn error_code(message: &str) -> bool {
    let Some((prefix, _)) = message.split_once(' ') else {
        return false;
    };
    matches!(
        prefix,
        "ERR"
            | "WRONGTYPE"
            | "NOPERM"
            | "NOAUTH"
            | "OOM"
            | "NOSCRIPT"
            | "BUSY"
            | "CROSSSLOT"
            | "TRYAGAIN"
            | "READONLY"
            | "CLUSTERDOWN"
            | "MASTERDOWN"
            | "LOADING"
            | "EXECABORT"
    )
}

fn append_runtime_error(out: &mut Vec<u8>, message: &str) {
    replies::line(
        out,
        if error_code(message) { b"-" } else { b"-ERR " },
        message.as_bytes(),
    );
}
