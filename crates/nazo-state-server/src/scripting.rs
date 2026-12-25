//! Server-side routing and bounded script cache.
mod bit;
mod cjson;
mod coroutines;
mod function_commands;
mod function_vm;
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
mod strings;
mod tables;
mod transaction_cache;
mod utf8;
pub(super) use function_commands::{
    Functions, ReadControl as FunctionRead, WriteControl as FunctionWrite, queued as queued_fcall,
};
pub(crate) use function_vm::validate_catalog;
pub(super) use function_vm::{CatalogExec, Invocation};
pub(crate) use transaction_cache::{Control, ExecCache};
mod random;
mod replies;
mod scope_proof;
mod vm;
use omnilua::{Error, Lua, Value};
pub(crate) use vm::MAX_BYTES;
use vm::{MAX_ARGUMENTS, Script, invalid};

use crate::{
    engine::{self, Engine, ReadReply},
    resp::{self, Args},
    resp_codec::{self, Frame, RespVersion},
    session::Waiters,
};
use sha1::{Digest as _, Sha1};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::{Arc, Mutex, OnceLock, RwLock, mpsc},
};

const MAX_LOADED: usize = 128;
const MAX_EVAL: usize = 500;
use crate::script_budget::SCRIPT_FRAME_BYTES as MAX_REPLY_FRAME;

type ScriptId = [u8; 40];

#[derive(Clone)]
struct CachedScript {
    source: Arc<[u8]>,
    bounded_read: Option<scope_proof::ReadProof>,
    // No recency for explicitly loaded scripts.
    rank: Option<u128>,
}

#[derive(Default)]
struct Scripts {
    json_config: cjson::Config,
    entries: BTreeMap<ScriptId, CachedScript>,
    recent: BTreeSet<(u128, ScriptId)>,
    clock: u128,
}

#[derive(Clone, Copy)]
enum Admission {
    Load,
    Eval,
}

impl Scripts {
    fn refresh(&mut self, id: ScriptId, expected: Option<&Arc<[u8]>>) {
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        if expected.is_some_and(|source| !Arc::ptr_eq(source, &entry.source)) {
            return;
        }
        if let Some(rank) = &mut entry.rank {
            self.recent.remove(&(*rank, id));
            self.clock += 1;
            *rank = self.clock;
            self.recent.insert((*rank, id));
        }
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    admission: RwLock<()>,
    pub(crate) interrupt: interrupt::Registry,
    state: Mutex<Scripts>,
    direct_owner: OnceLock<Arc<()>>,
}

fn retire_scripts(scripts: Scripts) {
    if scripts.entries.is_empty() {
        return;
    }
    // One process-wide reclaimer, initialized only by an async flush.
    // If it cannot keep up, release the bounded map on this thread,
    // never while holding the cache mutex and never grow a backlog.
    static RECLAIMER: OnceLock<Option<mpsc::SyncSender<Scripts>>> = OnceLock::new();
    let reclaimer = RECLAIMER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("nazo-script-reclaim".into())
            .spawn(move || {
                while let Ok(scripts) = rx.recv() {
                    drop(scripts);
                }
            })
            .ok()
            .map(|_| tx)
    });
    if let Some(reclaimer) = reclaimer {
        let _ = reclaimer.try_send(scripts);
    }
}

fn digest(source: &[u8]) -> [u8; 40] {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut digest = [0; 40];
    for (encoded, byte) in digest
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(Sha1::digest(source))
    {
        encoded[0] = HEX[(byte >> 4) as usize];
        encoded[1] = HEX[(byte & 15) as usize];
    }
    digest
}

impl Cache {
    fn lock(&self) -> io::Result<std::sync::MutexGuard<'_, Scripts>> {
        self.state
            .lock()
            .map_err(|_| io::Error::other("script cache lock poisoned"))
    }

    fn put(&self, source: &[u8], admission: Admission) -> io::Result<Option<ScriptId>> {
        let id = digest(source);
        let mut scripts = self.lock()?;
        if scripts.entries.contains_key(&id) {
            if matches!(admission, Admission::Eval) {
                scripts.refresh(id, None);
            }
            return Ok(Some(id));
        }
        let (rank, retired) = match admission {
            Admission::Load => {
                if scripts.entries.len() - scripts.recent.len() >= MAX_LOADED {
                    return Ok(None);
                }
                (None, None)
            }
            Admission::Eval => {
                let retired = if scripts.recent.len() == MAX_EVAL {
                    let (_, oldest) = scripts.recent.pop_first().expect("full script LRU");
                    scripts.entries.remove(&oldest)
                } else {
                    None
                };
                scripts.clock += 1;
                let rank = scripts.clock;
                scripts.recent.insert((rank, id));
                (Some(rank), retired)
            }
        };
        scripts.entries.insert(
            id,
            CachedScript {
                source: source.into(),
                bounded_read: scope_proof::ReadProof::parse(source),
                rank,
            },
        );
        drop(scripts);
        drop(retired);
        Ok(Some(id))
    }

    fn id(ascii: &[u8]) -> Option<ScriptId> {
        let mut id: ScriptId = ascii.try_into().ok()?;
        id.make_ascii_lowercase();
        Some(id)
    }

    fn get(&self, id: ScriptId) -> io::Result<Option<Arc<[u8]>>> {
        Ok(self
            .lock()?
            .entries
            .get(&id)
            .map(|entry| entry.source.clone()))
    }

    pub(super) fn exists(&self, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
        let scripts = self.lock()?;
        resp::array(out, a.len() - 2);
        for digest in a.tail(2) {
            let exists = Self::id(digest).is_some_and(|id| scripts.entries.contains_key(&id));
            resp::int(out, i64::from(exists));
        }
        Ok(())
    }

    fn command(
        &self,
        a: Args<'_>,
        out: &mut Vec<u8>,
        reclaim: impl FnOnce(Scripts, bool),
    ) -> io::Result<()> {
        let sub = a.get(1).unwrap_or_default();
        if sub.eq_ignore_ascii_case(b"HELP") && a.len() == 2 {
            resp::help(
                out,
                &[
                    "SCRIPT <subcommand> [<arg> ...]. Subcommands are:",
                    "EXISTS <sha1> [<sha1> ...]",
                    "    Check which digests are present in the script cache.",
                    "FLUSH [SYNC|ASYNC]",
                    "    Remove cached scripts; defaults to synchronous reclamation.",
                    "LOAD <script>",
                    "    Cache a script without executing it.",
                    "KILL",
                    "    Cancel an executing script before it writes.",
                    "DEBUG NO",
                    "    Leave interactive debugging disabled.",
                    "HELP",
                    "    Print this help.",
                ],
            );
        } else if sub.eq_ignore_ascii_case(b"DEBUG") && a.len() == 3 {
            let mode = a.at(2);
            if mode.eq_ignore_ascii_case(b"NO") {
                out.extend_from_slice(resp::OK);
            } else if mode.eq_ignore_ascii_case(b"YES") || mode.eq_ignore_ascii_case(b"SYNC") {
                resp::error(out, "-ERR interactive Lua debugging is not supported");
            } else {
                resp::error(out, "-ERR Use SCRIPT DEBUG YES/SYNC/NO");
            }
        } else if sub.eq_ignore_ascii_case(b"LOAD") && a.len() == 3 {
            match Script::compile(a.at(2), &[], &[]) {
                Ok(_) => {
                    if let Some(id) = self.put(a.at(2), Admission::Load)? {
                        resp::bulk(out, Some(&id));
                    } else {
                        resp::error(out, "-ERR explicitly loaded script cache is full");
                    }
                }
                Err(error) => script_error(out, &error),
            }
        } else if sub.eq_ignore_ascii_case(b"EXISTS") {
            if a.len() < 3 {
                resp::wrong_arity(out, b"script|exists");
            } else {
                self.exists(a, out)?;
            }
        } else if sub.eq_ignore_ascii_case(b"FLUSH") {
            let asynchronous = match a.len() {
                2 => false,
                3 if a.at(2).eq_ignore_ascii_case(b"SYNC") => false,
                3 if a.at(2).eq_ignore_ascii_case(b"ASYNC") => true,
                _ => {
                    resp::error(out, "-ERR SCRIPT FLUSH only support SYNC|ASYNC option");
                    return Ok(());
                }
            };
            let retired = std::mem::take(&mut *self.lock()?);
            reclaim(retired, asynchronous);
            out.extend_from_slice(resp::OK);
        } else {
            resp::error(out, "-ERR invalid SCRIPT subcommand or arguments");
        }
        Ok(())
    }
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
        let _admission = waiters.scripts.admit()?;
        return waiters.scripts.command(a, out, transaction_cache::reclaim);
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
    let _admission = waiters.scripts.admit()?;
    let Some(eval) = Eval::prepare(&waiters.scripts, a, out, waiters.cluster_mode())? else {
        return Ok(());
    };
    let reply = crate::transaction::script_rows(
        db,
        database,
        waiters,
        &eval.keys,
        eval.scope_required,
        |store, query| {
            eval.run(
                &waiters.scripts,
                &waiters.scripts.interrupt,
                ScriptReplica::capture(waiters),
                &store,
                version,
                query,
            )
        },
    )?;
    out.extend_from_slice(&reply);
    eval.script.recycle();
    Ok(())
}

/// A query borrows the already-entered catalog and storage scope. No nested
/// acquisition and no service-path dispatch cost.
pub(super) type ScriptQuery<'a> = dyn for<'args> Fn(
        Args<'args>,
        RespVersion,
        &mut Vec<u8>,
        &mut crate::commands::NativeExecution<'_>,
    ) -> io::Result<bool>
    + 'a;

pub(crate) const SOURCE_LIMIT: usize = vm::MAX_SOURCE;

pub(crate) fn is_eval(verb: &[u8]) -> bool {
    [b"EVAL".as_slice(), b"EVAL_RO", b"EVALSHA", b"EVALSHA_RO"]
        .into_iter()
        .any(|name| verb.eq_ignore_ascii_case(name))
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
    let verb = args.at(0);
    if verb.eq_ignore_ascii_case(b"EVALSHA") || verb.eq_ignore_ascii_case(b"EVALSHA_RO") {
        let Some(id) = Cache::id(args.at(1)) else {
            return false;
        };
        let Ok(scripts) = cache.state.try_lock() else {
            return false;
        };
        scripts
            .entries
            .get(&id)
            .and_then(|entry| entry.bounded_read)
            .is_some_and(|proof| proof.permits(count, argv))
    } else {
        scope_proof::ReadProof::parse(args.at(1)).is_some_and(|proof| proof.permits(count, argv))
    }
}

/// Dynamic policy is inspected only when a service constraint requires it.
fn command_policy(
    db: &impl Engine,
    waiters: &Waiters,
    args: Args<'_>,
) -> io::Result<Option<vm::Policy>> {
    let verb = args.at(0);
    if !(is_eval(verb) || is_fcall(verb)) || args.len() < 3 || eval_key_count(args).is_err() {
        return Ok(None);
    }
    if is_eval(verb) {
        let cached =
            if verb.eq_ignore_ascii_case(b"EVALSHA") || verb.eq_ignore_ascii_case(b"EVALSHA_RO") {
                let Some(id) = Cache::id(args.at(1)) else {
                    return Ok(None);
                };
                let Some(source) = waiters.scripts.get(id)? else {
                    return Ok(None);
                };
                Some(source)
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
pub(crate) fn replica_script_entry(verb: &[u8]) -> bool {
    is_eval(verb) || is_fcall(verb)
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
        return FunctionWrite::parse(args)
            .is_none()
            .then_some("-ERR only function catalog writes may replicate");
    }
    if waiters.cluster_mode() && !routed {
        return Some("-ERR scripting is not supported in cluster or replay mode");
    }
    #[cfg(feature = "replication")]
    {
        let read_only =
            FunctionRead::parse(args).is_some() || args.at(0).eq_ignore_ascii_case(b"FCALL_RO");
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

struct Eval<'a> {
    source_or_digest: &'a [u8],
    keys: Vec<&'a [u8]>,
    script: Script,
    json_config: cjson::Config,
    cached: Option<(ScriptId, Arc<[u8]>)>,
    read_only: bool,
    scope_required: bool,
}

impl<'a> Eval<'a> {
    fn prepare(
        cache: &Cache,
        a: Args<'a>,
        out: &mut Vec<u8>,
        in_cluster: bool,
    ) -> io::Result<Option<Self>> {
        let verb = a.at(0);
        if a.len() < 3 {
            resp::wrong_arity(out, verb);
            return Ok(None);
        }
        let count = match eval_key_count(a) {
            Ok(count) => count,
            Err(reason) => {
                resp::error(out, reason);
                return Ok(None);
            }
        };
        if a.len() - 3 > MAX_ARGUMENTS {
            resp::error(out, "-ERR too many script arguments");
            return Ok(None);
        }
        let mut keys: Vec<_> = a.tail(3).take(count).collect();
        let argv: Vec<_> = a.tail(3 + count).collect();
        let by_digest =
            verb.eq_ignore_ascii_case(b"EVALSHA") || verb.eq_ignore_ascii_case(b"EVALSHA_RO");
        let cached = if by_digest {
            let resolved = if let Some(id) = Cache::id(a.at(1)) {
                cache.get(id)?.map(|source| (id, source))
            } else {
                None
            };
            if resolved.is_none() {
                resp::error(out, "-NOSCRIPT No matching script. Please use EVAL.");
                return Ok(None);
            }
            resolved
        } else {
            None
        };
        let source = cached.as_ref().map_or(a.at(1), |(_, s)| s.as_ref());
        let json_config = cache.lock()?.json_config.clone();
        let direct_call = ldb::current().is_none() && scope_proof::fixed_call(source, &keys, &argv);
        let owner = direct_call.then(|| cache.direct_owner.get_or_init(|| Arc::new(())));
        let script = match Script::compile_for(source, &keys, &argv, direct_call, owner) {
            Ok(script) => script,
            Err(error) => {
                script_error(out, &error);
                return Ok(None);
            }
        };
        if let Some(reason) = script.policy.cluster_rejection(in_cluster) {
            resp::error(out, &format!("-ERR {reason}"));
            return Ok(None);
        }
        let read_only_verb = eval_read_only(verb);
        if read_only_verb && script.policy.declared && !script.policy.no_writes {
            resp::error(
                out,
                "-ERR Can not execute a script with write flag using *_ro command.",
            );
            return Ok(None);
        }
        if script.policy.denies_oom() && crate::memory_controls::Pressure::script_oom() {
            resp::error(
                out,
                "-OOM command not allowed when used memory > 'maxmemory'.",
            );
            return Ok(None);
        }
        if !by_digest {
            cache.put(source, Admission::Eval)?;
        }
        let read_only = read_only_verb || script.policy.no_writes;
        let scope_required = !direct_call;
        keys.sort_unstable();
        keys.dedup();
        Ok(Some(Self {
            source_or_digest: a.at(1),
            keys,
            script,
            json_config,
            cached,
            read_only,
            scope_required,
        }))
    }

    fn run(
        &self,
        cache: &Cache,
        registry: &interrupt::Registry,
        replica: ScriptReplica,
        store: &impl Engine,
        version: RespVersion,
        query: Option<&ScriptQuery<'_>>,
    ) -> io::Result<Vec<u8>> {
        if let Some(reason) = replica.reject(self.script.policy, self.read_only) {
            let mut reply = Vec::new();
            resp::error(&mut reply, reason);
            return Ok(reply);
        }
        let Some(active) = registry.begin(interrupt::Kind::Eval) else {
            let mut reply = Vec::new();
            resp::error(&mut reply, interrupt::BUSY);
            return Ok(reply);
        };
        if let Some((id, source)) = &self.cached {
            cache.lock()?.refresh(*id, Some(source));
        }
        let mut reply = Vec::new();
        let mut host_error = None;
        let deny_oom =
            !self.script.policy.allow_oom && crate::memory_controls::Pressure::script_oom();
        let result = self.script.run_controlled(
            active.token(),
            self.json_config.clone(),
            |lua, args, inner| {
                if host_error.is_some() {
                    return Err(invalid("script storage error"));
                }
                let mut read_value = None;
                let response = execute_nested_with(
                    store,
                    args,
                    ScriptExecution {
                        keys: &self.keys,
                        read_only: self.read_only,
                        deny_oom,
                        replica,
                        inner,
                        turn: active.token(),
                        query,
                    },
                    |out, read| {
                        let Some(size) = nested_read_size(out, &read, inner) else {
                            return 0;
                        };
                        read_value = Some(replies::read_to_lua(lua, read, inner));
                        size
                    },
                );
                match response {
                    Ok(reply) => {
                        let reply = reply.map_err(invalid)?;
                        if reply.is_empty()
                            && let Some(value) = read_value
                        {
                            return value;
                        }
                        nested_reply(lua, &reply, inner)
                    }
                    Err(error) => {
                        host_error = Some(error);
                        Err(invalid("script storage error"))
                    }
                }
            },
            |value, inner| replies::write(&mut reply, version, inner, value),
        );
        let killed = active.finished_cancelled();
        if let Some(error) = host_error {
            return Err(error);
        }
        if killed {
            reply.clear();
            resp::error(&mut reply, interrupt::Kind::Eval.killed_error());
            return Ok(reply);
        }
        if ldb::current().is_some_and(|driver| driver.aborted()) {
            reply.clear();
            resp::error(&mut reply, "-ERR Lua debugging aborted");
            return Ok(reply);
        }
        if result.is_ok() {
            self.script.mark_reusable();
        }
        if let Err(error) = result {
            reply.clear();
            let id = self
                .cached
                .as_ref()
                .map_or_else(|| digest(self.source_or_digest), |(id, _)| *id);
            let message = runtime_error_message(&error, "user_script", &id);
            append_runtime_error(&mut reply, &message);
        }
        Ok(reply)
    }
}

pub(super) fn unavailable_for_queued_eval(
    waiters: &Waiters,
    cluster_routed: bool,
) -> Option<&'static str> {
    unavailable_in(waiters, true, cluster_routed)
}

pub(super) struct QueuedEval<'a> {
    pub cache: &'a Cache,
    pub cluster_routed: bool,
    pub version: RespVersion,
}

/// Run inside the existing EXEC commit. Do not re-enter script_rows or use
/// the real db for nested commands while the transaction holds its locks.
pub(super) fn queued_eval(
    store: &impl Engine,
    waiters: &Waiters,
    context: QueuedEval<'_>,
    a: Args<'_>,
    out: &mut Vec<u8>,
    indexed: impl Fn(&[u8]) -> bool,
    query: Option<&ScriptQuery<'_>>,
) -> io::Result<()> {
    let QueuedEval {
        cache,
        cluster_routed,
        version,
    } = context;
    if let Some(reason) = unavailable_for_queued_eval(waiters, cluster_routed) {
        resp::error(out, reason);
        return Ok(());
    }
    let Some(eval) = Eval::prepare(cache, a, out, waiters.cluster_mode())? else {
        return Ok(());
    };
    if check_queued_keys(&eval.keys, indexed, out) {
        out.extend_from_slice(&eval.run(
            cache,
            &waiters.scripts.interrupt,
            ScriptReplica::capture(waiters),
            store,
            version,
            query,
        )?);
        eval.script.recycle();
    }
    Ok(())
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

fn check_queued_keys(keys: &[&[u8]], indexed: impl Fn(&[u8]) -> bool, out: &mut Vec<u8>) -> bool {
    if keys.iter().any(|key| indexed(key)) {
        KeyRejection::Indexed.reply(out);
        return false;
    }
    true
}

#[cfg(test)]
fn execute_nested(
    store: &impl Engine,
    keys: &[&[u8]],
    read_only: bool,
    argv: &[Vec<u8>],
    inner: RespVersion,
) -> io::Result<Result<Vec<u8>, &'static str>> {
    let registry = interrupt::Registry::default();
    let turn = registry.begin(interrupt::Kind::Eval).unwrap();
    execute_nested_with(
        store,
        argv,
        ScriptExecution {
            keys,
            read_only,
            deny_oom: false,
            replica: ScriptReplica::default(),
            inner,
            turn: turn.token(),
            query: None,
        },
        |out, read| {
            let Some(size) = nested_read_size(out, &read, inner) else {
                return 0;
            };
            match read {
                ReadReply::Array(values) => resp::append_array(out, values, size, inner),
                value => value.append(out, inner),
            }
            0
        },
    )
}

fn execute_nested_controlled(
    store: &impl Engine,
    keys: &[&[u8]],
    read_only: bool,
    argv: &[Vec<u8>],
    inner: RespVersion,
    turn: &interrupt::Turn,
    query: Option<&ScriptQuery<'_>>,
) -> io::Result<Result<replies::FunctionReply, &'static str>> {
    let mut owned = None;
    execute_nested_with(
        store,
        argv,
        ScriptExecution {
            keys,
            read_only,
            deny_oom: false, // Function policy is checked on the owning VM before invocation.
            replica: turn.frame().replica,
            inner,
            turn,
            query,
        },
        |out, read| {
            let Some(size) = nested_read_size(out, &read, inner) else {
                return 0;
            };
            owned = Some(replies::FunctionReply::from_read(read, size));
            size
        },
    )
    .map(|result| {
        result.map(|wire| {
            if wire.is_empty()
                && let Some(owned) = owned
            {
                return owned;
            }
            replies::FunctionReply::Encoded(wire)
        })
    })
}

struct ScriptExecution<'a, 'q> {
    keys: &'a [&'a [u8]],
    read_only: bool,
    deny_oom: bool,
    replica: ScriptReplica,
    inner: RespVersion,
    turn: &'a interrupt::Turn,
    query: Option<&'a ScriptQuery<'q>>,
}

fn execute_nested_with(
    store: &impl Engine,
    argv: &[Vec<u8>],
    execution: ScriptExecution<'_, '_>,
    emit_read: impl FnOnce(&mut Vec<u8>, ReadReply<'_>) -> usize,
) -> io::Result<Result<Vec<u8>, &'static str>> {
    let ScriptExecution {
        keys,
        read_only,
        deny_oom,
        replica,
        inner,
        turn,
        query,
    } = execution;
    let Some(verb) = argv.first() else {
        return Ok(Err("missing script command"));
    };
    let mut word = [0; 32];
    let Some(name) = engine::command_word(verb, &mut word) else {
        return Ok(Err("ERR Unknown Redis command called from script"));
    };
    let refs: smallvec::SmallVec<[&[u8]; 8]> = argv.iter().map(Vec::as_slice).collect();
    let args = Args::Borrowed(&refs);
    let Some((_, metadata)) = crate::commands::metadata::resolve(args) else {
        return Ok(Err("ERR Unknown Redis command called from script"));
    };
    let read = !metadata.script_writes();
    if metadata.details().flags().contains(&"noscript") || (!read && read_only) {
        return Ok(Err("command is not allowed in this script"));
    }
    if !crate::transaction::script_scope_supports(args, name) {
        // Use public arity only to classify a rejected plan. Some legacy
        // search commands advertise a different arity from their native plan;
        // do not use metadata to reject any plan that the engine admitted.
        if !metadata.family && !metadata.accepts_arity(argv.len()) {
            return Ok(Err(
                "ERR Wrong number of args calling Redis command from script",
            ));
        }
        return Ok(Err("command is not allowed in this script"));
    }
    if replica.stale && !metadata.details().flags().contains(&"stale") {
        return Ok(Err("ERR Can not execute the command on a stale replica"));
    }
    if let Err(error) = crate::commands::visit_keys(args, 0, metadata, |key, flags| {
        // Sharded pub/sub channels have a routing spec but are not data keys.
        // ACL still checks the channel. A cluster script must prove that
        // its declared slot owns the shard publication before effects escape.
        if flags
            .as_array()
            .is_some_and(|flags| flags.iter().any(|flag| flag.as_str() == Some("not_key")))
        {
            if !store.cluster_mode()
                || keys.first().is_some_and(|declared| {
                    crate::hash_slot::slot(declared) == crate::hash_slot::slot(key)
                })
            {
                return Ok(());
            }
            return Err("script shard channel is outside the declared slot");
        }
        keys.binary_search(&key)
            .map(|_| ())
            .map_err(|_| "script accessed an undeclared key")
    }) {
        return Ok(Err(error.strip_prefix('-').unwrap_or(error)));
    }
    if !crate::acl::current_allowed(args) {
        return Ok(Err("ACL denied script command"));
    }
    if replica.follower && !read && !read_only {
        return Ok(Err("READONLY You can't write against a read only replica."));
    }
    if deny_oom && metadata.deny_oom && !turn.write_started() {
        return Ok(Err(
            "OOM command not allowed when used memory > 'maxmemory'.",
        ));
    }
    if ldb::current().is_some_and(|driver| driver.aborted()) {
        return Ok(Err("Lua debugging aborted"));
    }
    if turn.cancelled() || !read && !turn.start_write() {
        return Ok(Err("Script killed by user with SCRIPT KILL..."));
    }
    let mut reply = Vec::new();
    // Effects are published by the enclosing staged scope, not this call.
    // The catalog and database scope were acquired before storage, just as EXEC.
    if crate::search::is_command(name) {
        let Some(query) = query else {
            #[cfg(feature = "search")]
            crate::search::script_without_catalog(store, args, &mut reply);
            #[cfg(not(feature = "search"))]
            resp::error(
                &mut reply,
                "-ERR search catalog is not available in this script",
            );
            return Ok(Ok(reply));
        };
        let mut emit = Some(emit_read);
        let mut sink = |out: &mut Vec<u8>, read: ReadReply<'_>| {
            if let Some(emit) = emit.take() {
                emit(out, read);
            }
        };
        let mut execution = crate::commands::NativeExecution {
            budget: crate::script_budget::EXECUTION,
            sink: Some(&mut sink),
        };
        if let Err(error) = query(args, inner, &mut reply, &mut execution) {
            if error
                .get_ref()
                .is_some_and(|cause| cause.is::<crate::pipeline::UndeclaredKey>())
            {
                return Ok(Err("script accessed an undeclared key"));
            }
            if error.kind() == io::ErrorKind::InvalidInput {
                reply.clear();
                crate::commands::native_error(&mut reply, &error);
            } else {
                return Err(error);
            }
        }
        if reply.len() > MAX_REPLY_FRAME {
            return Ok(Err("command reply exceeds budget"));
        }
        return Ok(Ok(reply));
    }
    let result = engine::execute_version_with::<false, true>(
        store,
        args,
        Some(name),
        &mut reply,
        inner,
        crate::script_budget::EXECUTION,
        emit_read,
    );
    if let Err(error) = result {
        if error
            .get_ref()
            .is_some_and(|cause| cause.is::<crate::pipeline::UndeclaredKey>())
        {
            return Ok(Err("script accessed an undeclared key"));
        }
        if error.kind() == io::ErrorKind::InvalidInput {
            reply.clear();
            crate::commands::native_error(&mut reply, &error);
        } else {
            return Err(error);
        }
    }
    Ok(Ok(reply))
}

fn integer_reply_size(n: i64) -> usize {
    n.unsigned_abs().checked_ilog10().unwrap_or(0) as usize + usize::from(n < 0) + 4
}

fn nested_read_size(out: &mut Vec<u8>, read: &ReadReply<'_>, inner: RespVersion) -> Option<usize> {
    match read {
        ReadReply::Null | ReadReply::Value { bytes: None, .. } => Some(resp::nil(inner).len()),
        ReadReply::Status(s) => Some(s.len() + 3),
        ReadReply::Integer(n) => Some(integer_reply_size(*n)),
        ReadReply::Score(_) => Some(48),
        ReadReply::Scores(values) if values.len() < MAX_ARGUMENTS => Some(8 + values.len() * 48),
        ReadReply::RankScore(_, _) => Some(80),
        ReadReply::Unsigned(n) => Some(if *n <= i64::MAX as u64 {
            integer_reply_size(*n as i64)
        } else {
            30
        }),
        ReadReply::BorrowedScores(page) => {
            page.wire_bound(inner, crate::script_budget::reply_limits())
        }
        ReadReply::IndexedValues(page) => page.wire_bound(crate::script_budget::reply_limits()),
        ReadReply::Coordinates(points)
            if 1 + points.len() + 2 * points.iter().flatten().count() <= MAX_ARGUMENTS =>
        {
            Some(8 + points.len() * 80)
        }
        ReadReply::GeoHits(page) => page.wire_bound(crate::script_budget::reply_limits()),
        ReadReply::NumericFields(fields) if fields.len() * 2 < MAX_ARGUMENTS => Some(
            8 + fields
                .iter()
                .map(|(name, _)| name.len() + 48)
                .sum::<usize>(),
        ),
        ReadReply::Selection(page) => crate::engine::selection::selection_bound(
            page.key,
            page.rows.view(),
            inner,
            crate::script_budget::reply_limits(),
        ),

        ReadReply::OptionalIntegers(values) if values.len() < MAX_ARGUMENTS => Some(
            3 + resp::decimal_digits(values.len())
                + values
                    .iter()
                    .map(|v| v.map_or(resp::nil(inner).len(), integer_reply_size))
                    .sum::<usize>(),
        ),
        #[cfg(feature = "json")]
        ReadReply::JsonValues(page) => Some(page.wire_bound),
        #[cfg(feature = "json")]
        ReadReply::JsonRead(page) => Some(page.wire_bound),
        #[cfg(feature = "json")]
        ReadReply::JsonDocument(page) => Some(page.wire_bound),
        #[cfg(any(feature = "probabilistic", feature = "vector"))]
        ReadReply::Boolean(_) => Some(4),
        #[cfg(feature = "vector")]
        ReadReply::VectorInfo(_) => Some(512),
        #[cfg(feature = "vector")]
        ReadReply::VectorHits(page) => page.wire_bound(inner, crate::script_budget::reply_limits()),
        #[cfg(feature = "vector")]
        ReadReply::VectorEmbedding(values) => Some(8 + values.len() * 40),
        #[cfg(feature = "vector")]
        ReadReply::VectorRaw(raw) => Some(128 + raw.data.len()),
        #[cfg(feature = "vector")]
        ReadReply::VectorLinks(page) => {
            page.wire_bound(inner, crate::script_budget::reply_limits())
        }
        // Fixed-size response: at most two numbers, regardless of series size.
        #[cfg(feature = "timeseries")]
        ReadReply::IntegerDouble(_) => Some(64),
        #[cfg(feature = "timeseries")]
        ReadReply::SeriesRows(rows) if rows.len() * 3 < MAX_ARGUMENTS => Some(8 + rows.len() * 64),
        #[cfg(feature = "timeseries")]
        ReadReply::SeriesAligned(page) => page.wire_bound(crate::script_budget::reply_limits()),
        #[cfg(feature = "timeseries")]
        ReadReply::SeriesQuery(page) => page.wire_bound(crate::script_budget::reply_limits()),
        #[cfg(feature = "timeseries")]
        ReadReply::SeriesInfo(page) => page
            .as_ref()?
            .wire_bound(crate::script_budget::reply_limits()),
        #[cfg(feature = "probabilistic")]
        ReadReply::SketchFlags { values, .. } if values.len() < MAX_ARGUMENTS => Some(
            8 + values
                .iter()
                .map(|value| {
                    value
                        .as_ref()
                        .map_or_else(|e| e.to_string().len() + 3, |_| 4)
                })
                .sum::<usize>(),
        ),
        #[cfg(any(feature = "probabilistic", feature = "timeseries"))]
        ReadReply::IntegerResults { values, .. } if values.len() < MAX_ARGUMENTS => Some(
            8 + values
                .iter()
                .map(|value| {
                    value
                        .as_ref()
                        .map_or_else(|e| e.to_string().len() + 8, |_| 24)
                })
                .sum::<usize>(),
        ),
        #[cfg(feature = "probabilistic")]
        ReadReply::SketchItems(rows) if rows.len() < MAX_ARGUMENTS => {
            let size = rows.iter().try_fold(8usize, |size, row| {
                let len = match row {
                    Ok(Some(item)) => crate::commands::probabilistic::topk_member(item).len() + 16,
                    Ok(None) => 8,
                    Err(e) => e.to_string().len() + 3,
                };
                size.checked_add(len)
            })?;
            (size <= MAX_REPLY_FRAME).then_some(size)
        }
        #[cfg(feature = "probabilistic")]
        ReadReply::SketchList { rows, with_count }
            if rows.len() * if *with_count { 2 } else { 1 } < MAX_ARGUMENTS =>
        {
            let size = rows.iter().try_fold(8usize, |size, (item, _)| {
                size.checked_add(
                    crate::commands::probabilistic::topk_member(item).len()
                        + 16
                        + if *with_count { 24 } else { 0 },
                )
            })?;
            (size <= MAX_REPLY_FRAME).then_some(size)
        }
        #[cfg(feature = "probabilistic")]
        ReadReply::SketchChunk(chunk) => Some(40 + chunk.data.map_or(0, <[u8]>::len)),
        #[cfg(feature = "probabilistic")]
        ReadReply::SketchDouble(_) => Some(40),
        #[cfg(feature = "probabilistic")]
        ReadReply::SketchDoubles(values) if values.len() < MAX_ARGUMENTS => {
            Some(8 + 40 * values.len())
        }
        #[cfg(feature = "probabilistic")]
        ReadReply::SketchInfo { fields, .. } if fields.len() * 2 < MAX_ARGUMENTS => Some(
            8 + fields
                .iter()
                .map(|(name, _)| name.len() + 32)
                .sum::<usize>(),
        ),
        ReadReply::StreamRange(page) => Some(page.wire_bound()),
        ReadReply::StreamBatch(page) => Some(page.wire_bound()),
        ReadReply::GroupRead(page) => Some(page.as_ref().expect("reply present").wire_bound()),
        ReadReply::ClaimRead(page) => Some(page.as_ref().expect("reply present").wire_bound()),
        ReadReply::StreamInfo(page) => Some(page.as_ref().expect("reply present").wire_bound()),
        ReadReply::Scan(page) => Some(page.wire_bound()),
        ReadReply::Collection(page) => Some(page.as_ref()?.wire_bound()),
        ReadReply::HashPairs(page) => Some(page.bound),
        #[cfg(feature = "search")]
        ReadReply::Suggestion(page) => Some(page.bound),
        ReadReply::DecimalPair(values) => {
            Some(8 + values.iter().map(|v| v.len() + 16).sum::<usize>())
        }
        ReadReply::Lcs(page, _) => {
            Some(64 + page.as_ref().expect("reply present").matches.len() * 128)
        }
        ReadReply::PendingSummary(_, bound) | ReadReply::PendingRows(_, bound) => Some(*bound),
        ReadReply::Numbers { values, boolean } if values.len() < MAX_ARGUMENTS => Some(
            3 + resp::decimal_digits(values.len())
                + if *boolean {
                    values.len() * 4
                } else {
                    values
                        .iter()
                        .copied()
                        .map(integer_reply_size)
                        .sum::<usize>()
                },
        ),
        ReadReply::Value {
            bytes: Some(bytes), ..
        } if bytes.len() <= MAX_BYTES => Some(bytes.len() + resp::decimal_digits(bytes.len()) + 5),
        #[cfg(feature = "search")]
        ReadReply::SearchAggregate(page) => Some(page.as_ref().expect("reply present").bound),
        #[cfg(feature = "search")]
        ReadReply::Hybrid(page) => Some(page.as_ref().expect("reply present").bound),
        #[cfg(feature = "search")]
        ReadReply::LegacyDocuments(page) => Some(page.as_ref().expect("reply present").bound),
        #[cfg(feature = "search")]
        ReadReply::Spell(page) => Some(page.bound),
        #[cfg(feature = "search")]
        ReadReply::SearchProjection(page) => Some(page.as_ref().expect("reply present").bound()),
        #[cfg(feature = "search")]
        ReadReply::SearchProfile(page) => Some(page.bound),
        #[cfg(feature = "search")]
        ReadReply::SearchStatusNames(names) => Some(
            names
                .iter()
                .fold(16usize, |sum, name| sum.saturating_add(name.len() + 8)),
        ),
        #[cfg(feature = "search")]
        ReadReply::SearchPlan(text, lines) => {
            Some(text.len().saturating_mul(2).saturating_add(if *lines {
                text.split('\n').count() * 3 + 8
            } else {
                16
            }))
        }
        #[cfg(feature = "search")]
        ReadReply::SearchSynonyms(terms) => {
            Some(terms.iter().fold(32usize, |sum, (term, groups)| {
                groups
                    .iter()
                    .fold(sum.saturating_add(term.len() + 32), |sum, group| {
                        sum.saturating_add(group.len() + 16)
                    })
            }))
        }
        #[cfg(feature = "search")]
        ReadReply::SearchFields(page) => {
            match page.wire_bound(inner, crate::script_budget::reply_limits()) {
                Some(size) => Some(size),
                None => {
                    resp::error(out, "-ERR command reply exceeds budget");
                    None
                }
            }
        }
        #[cfg(feature = "search")]
        ReadReply::SearchIds(page) => {
            match page.wire_bound(inner, crate::script_budget::reply_limits()) {
                Some(size) => Some(size),
                None => {
                    resp::error(out, "-ERR command reply exceeds budget");
                    None
                }
            }
        }
        ReadReply::Array(values) | ReadReply::Set(values)
            if values.len() < MAX_ARGUMENTS
                && values
                    .iter()
                    .flatten()
                    .all(|bytes| bytes.len() <= MAX_BYTES) =>
        {
            match resp::array_size_version(values, inner) {
                Ok(size) if size <= MAX_REPLY_FRAME => Some(size),
                _ => {
                    resp::error(out, "-ERR command reply exceeds budget");
                    None
                }
            }
        }
        _ => {
            resp::error(out, "-ERR command reply exceeds budget");
            None
        }
    }
}

fn nested_reply(lua: &Lua, reply: &[u8], inner: RespVersion) -> omnilua::Result<Value> {
    let limits = resp_codec::Limits {
        max_frame: MAX_REPLY_FRAME,
        max_bulk: MAX_BYTES,
        max_items: MAX_ARGUMENTS,
    };
    let Some((frame, _)) = resp_codec::decode(reply, inner, limits)
        .map_err(|_| invalid("invalid script command reply"))?
    else {
        return Err(invalid("incomplete script command reply"));
    };
    frame_to_lua(lua, frame, inner)
}

fn frame_to_lua(lua: &Lua, frame: Frame<'_>, inner: RespVersion) -> omnilua::Result<Value> {
    match frame {
        Frame::Integer(n) => Ok(Value::Integer(n)),
        Frame::Double(n) => nested_double(lua, n),
        Frame::Bulk(s) => Ok(Value::String(lua.create_string(s)?)),
        Frame::BigNumber(s) => replies::tag(lua, "big_number", s),
        Frame::NullBulk | Frame::NullArray | Frame::Null => Ok(nested_null(inner)),
        Frame::Array(items) => {
            let table = lua.create_table()?;
            for (offset, item) in items.into_iter().enumerate() {
                let item = frame_to_lua(lua, item, inner)?;
                table.raw_set(offset + 1, item)?;
            }
            Ok(Value::Table(table))
        }
        Frame::Map(entries) => {
            let map = lua.create_table()?;
            for (key, value) in entries {
                map.raw_set(
                    frame_to_lua(lua, key, inner)?,
                    frame_to_lua(lua, value, inner)?,
                )?;
            }
            let reply = lua.create_table()?;
            reply.raw_set("map", map)?;
            Ok(Value::Table(reply))
        }
        Frame::Set(entries) => {
            let set = lua.create_table()?;
            for key in entries {
                set.raw_set(frame_to_lua(lua, key, inner)?, true)?;
            }
            let reply = lua.create_table()?;
            reply.raw_set("set", set)?;
            Ok(Value::Table(reply))
        }
        Frame::Simple(s) => {
            let table = lua.create_table()?;
            table.raw_set("ok", lua.create_string(s)?)?;
            Ok(Value::Table(table))
        }
        Frame::Error(s) => replies::tag(lua, "err", s),
        _ => Err(invalid("unsupported script command reply")),
    }
}

fn nested_double(lua: &Lua, number: f64) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    table.raw_set("double", Value::Number(number))?;
    Ok(Value::Table(table))
}

fn nested_null(version: RespVersion) -> Value {
    if version == RespVersion::Resp3 {
        Value::Nil
    } else {
        Value::Boolean(false)
    }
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

#[cfg(test)]
#[path = "../tests/unit/scripting_cache.rs"]
mod tests;
