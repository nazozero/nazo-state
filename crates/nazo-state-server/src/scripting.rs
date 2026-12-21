//! Server-side routing and bounded script cache.
mod bit;
mod cjson;
mod function_commands;
mod function_vm;
pub(crate) mod interrupt;
pub(crate) mod ldb;
mod logging;
mod lua_format;
mod lua_struct;
mod msgpack;
mod patterns;
mod strings;
mod tables;
mod transaction_cache;
pub(super) use function_commands::{
    Functions, ReadControl as FunctionRead, WriteControl as FunctionWrite, queued as queued_fcall,
};
pub(crate) use function_vm::validate_catalog;
pub(super) use function_vm::{CatalogExec, Invocation};
pub(crate) use transaction_cache::{Control, ExecCache};
mod random;
mod replies;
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
    if let Some(reason) = unavailable_in(
        waiters,
        eval.then(|| eval_read_only(verb)),
        eval && cluster_routed,
    ) {
        resp::error(out, reason);
        return Ok(());
    }
    let _admission = waiters.scripts.admit()?;
    let Some(eval) = Eval::prepare(&waiters.scripts, a, out, waiters.cluster_mode())? else {
        return Ok(());
    };
    let reply = crate::transaction::script_rows(db, database, waiters, &eval.keys, |store| {
        eval.run(&waiters.scripts, &waiters.scripts.interrupt, store, version)
    })?;
    out.extend_from_slice(&reply);
    Ok(())
}

pub(crate) const SOURCE_LIMIT: usize = vm::MAX_SOURCE;

pub(crate) fn is_eval(verb: &[u8]) -> bool {
    [b"EVAL".as_slice(), b"EVAL_RO", b"EVALSHA", b"EVALSHA_RO"]
        .into_iter()
        .any(|name| verb.eq_ignore_ascii_case(name))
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
        if waiters.follower.active() && (!read_only || waiters.follower.stale()) {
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
    unavailable_in(waiters, None, false)
}

fn unavailable_in(
    waiters: &Waiters,
    #[cfg_attr(not(feature = "replication"), allow(unused_variables))] standalone_eval: Option<
        bool,
    >,
    routed_eval: bool,
) -> Option<&'static str> {
    if crate::replay::replaying() || (waiters.cluster_mode() && !routed_eval) {
        return Some("-ERR scripting is not supported in cluster or replay mode");
    }
    #[cfg(feature = "replication")]
    {
        if waiters.follower.active() {
            if standalone_eval != Some(true) {
                return Some("-ERR scripting is not supported while replication is active");
            }
            // Redis marks the command itself stale-capable for scripts opting in.
            // This runtime does not expose that script flag; use the normal
            // replica policy for all client read-only evaluations.
            if waiters.follower.stale() {
                return Some(crate::replication::follower::STALE_ERROR);
            }
        }
        if waiters.primary.active()
            && !(standalone_eval.is_some() && crate::replication::effects::collecting())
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
    keys: Vec<&'a [u8]>,
    script: Script,
    json_config: cjson::Config,
    cached: Option<(ScriptId, Arc<[u8]>)>,
    read_only: bool,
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
        let script = match Script::compile(source, &keys, &argv) {
            Ok(script) => script,
            Err(error) => {
                script_error(out, &error);
                return Ok(None);
            }
        };
        if script.policy.no_cluster && in_cluster {
            resp::error(
                out,
                "-ERR Can not run script on cluster, 'no-cluster' flag is set.",
            );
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
        if !by_digest {
            cache.put(source, Admission::Eval)?;
        }
        let read_only = read_only_verb || script.policy.no_writes;
        keys.sort_unstable();
        keys.dedup();
        Ok(Some(Self {
            keys,
            script,
            json_config,
            cached,
            read_only,
        }))
    }

    fn run(
        &self,
        cache: &Cache,
        registry: &interrupt::Registry,
        store: &impl Engine,
        version: RespVersion,
    ) -> io::Result<Vec<u8>> {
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
        let result = self.script.run_controlled(
            active.token(),
            self.json_config.clone(),
            |lua, args, inner| {
                if host_error.is_some() {
                    return Err(invalid("script storage error"));
                }
                let response = execute_nested_controlled(
                    store,
                    &self.keys,
                    self.read_only,
                    args,
                    inner,
                    active.token(),
                );
                match response {
                    Ok(reply) => nested_reply(lua, &reply.map_err(invalid)?, inner),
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
        if let Err(error) = result {
            reply.clear();
            script_error(&mut reply, &error);
        }
        Ok(reply)
    }
}

pub(super) fn unavailable_for_queued_eval(
    waiters: &Waiters,
    cluster_routed: bool,
) -> Option<&'static str> {
    unavailable_in(waiters, Some(false), cluster_routed)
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
    if check_queued_keys(store, &eval.keys, indexed, out)? {
        out.extend_from_slice(&eval.run(cache, &waiters.scripts.interrupt, store, version)?);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub(super) enum KeyRejection {
    Indexed,
    TooLarge,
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
            Self::TooLarge => "-ERR script key exceeds the configured value limit",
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

fn check_queued_keys(
    store: &impl Engine,
    keys: &[&[u8]],
    indexed: impl Fn(&[u8]) -> bool,
    out: &mut Vec<u8>,
) -> io::Result<bool> {
    for key in keys {
        if indexed(key) {
            KeyRejection::Indexed.reply(out);
            return Ok(false);
        }
        if store.get(key, |row| row.is_some_and(|v| v.len() > MAX_BYTES))? {
            KeyRejection::TooLarge.reply(out);
            return Ok(false);
        }
    }
    Ok(true)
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
    execute_nested_controlled(store, keys, read_only, argv, inner, turn.token())
}

fn execute_nested_controlled(
    store: &impl Engine,
    keys: &[&[u8]],
    read_only: bool,
    argv: &[Vec<u8>],
    inner: RespVersion,
    turn: &interrupt::Turn,
) -> io::Result<Result<Vec<u8>, &'static str>> {
    let Some((verb, rest)) = argv.split_first() else {
        return Ok(Err("missing script command"));
    };
    let is = |word: &[u8]| verb.eq_ignore_ascii_case(word);
    let one_key_read = [
        b"GET".as_slice(),
        b"STRLEN",
        b"TYPE",
        b"TTL",
        b"PTTL",
        b"EXPIRETIME",
        b"PEXPIRETIME",
        b"HLEN",
        b"LLEN",
        b"SCARD",
        b"ZCARD",
        b"XLEN",
    ]
    .into_iter()
    .any(is);
    let sorted_read = [
        b"ZRANGE".as_slice(),
        b"ZREVRANGE",
        b"ZRANGEBYSCORE",
        b"ZREVRANGEBYSCORE",
    ]
    .into_iter()
    .any(is)
        && rest.len() >= 3
        || is(b"ZCOUNT") && rest.len() == 3;
    let collection_read = ([b"HGETALL".as_slice(), b"HKEYS", b"HVALS", b"SMEMBERS"]
        .into_iter()
        .any(is)
        && rest.len() == 1)
        || (is(b"LRANGE") && rest.len() == 3)
        || ((is(b"HMGET") || is(b"SMISMEMBER")) && rest.len() >= 2);
    let list_pop = (is(b"LPOP") || is(b"RPOP")) && (1..=2).contains(&rest.len());
    let list_edit = ([b"LSET".as_slice(), b"LTRIM", b"LREM"].into_iter().any(is)
        && rest.len() == 3)
        || (is(b"LINSERT") && rest.len() == 4);
    let string_write = is(b"APPEND") && rest.len() == 2 || is(b"SETRANGE") && rest.len() == 3;
    let bitmap_write = is(b"SETBIT") && rest.len() == 3;
    let bitmap_read = (is(b"GETBIT") && rest.len() == 2)
        || (is(b"BITCOUNT") && matches!(rest.len(), 1 | 3 | 4))
        || (is(b"BITPOS") && (2..=5).contains(&rest.len()));
    let alternating_keys = is(b"MSET") || is(b"MSETNX");
    let no_key_read = (is(b"PING") && rest.len() <= 1)
        || (is(b"ECHO") && rest.len() == 1)
        || (is(b"TIME") && rest.is_empty());
    let (read, key_count) = if no_key_read {
        (true, 0)
    } else if (one_key_read && rest.len() == 1)
        || ([
            b"HGET".as_slice(),
            b"HEXISTS",
            b"HSTRLEN",
            b"LINDEX",
            b"SISMEMBER",
            b"ZSCORE",
            b"ZRANK",
            b"ZREVRANK",
        ]
        .into_iter()
        .any(is)
            && rest.len() == 2)
        || ((is(b"GETRANGE") || is(b"SUBSTR")) && rest.len() == 3)
        || sorted_read
        || bitmap_read
        || collection_read
        || (is(b"ZMSCORE") && rest.len() >= 2)
        || ((is(b"ZRANK") || is(b"ZREVRANK"))
            && rest.len() == 3
            && rest[2].eq_ignore_ascii_case(b"WITHSCORE"))
    {
        (true, 1)
    } else if (is(b"EXISTS") || is(b"MGET") || is(b"TOUCH")) && !rest.is_empty() {
        (true, rest.len())
    } else if (is(b"DEL") || is(b"UNLINK")) && !rest.is_empty() {
        (false, rest.len())
    } else if alternating_keys && !rest.is_empty() && rest.len().is_multiple_of(2) {
        (false, rest.len() / 2)
    } else if ([b"INCR".as_slice(), b"DECR", b"GETDEL", b"PERSIST"]
        .into_iter()
        .any(is)
        && rest.len() == 1)
        || ([
            b"INCRBY".as_slice(),
            b"DECRBY",
            b"INCRBYFLOAT",
            b"GETSET",
            b"SETNX",
        ]
        .into_iter()
        .any(is)
            && rest.len() == 2)
        || ([b"SETEX".as_slice(), b"PSETEX"].into_iter().any(is) && rest.len() == 3)
        || (is(b"SET") && rest.len() >= 2)
        || (is(b"GETEX") && !rest.is_empty())
        || ([b"EXPIRE".as_slice(), b"PEXPIRE", b"EXPIREAT", b"PEXPIREAT"]
            .into_iter()
            .any(is)
            && rest.len() >= 2)
        || ([
            b"LPUSH".as_slice(),
            b"RPUSH",
            b"LPUSHX",
            b"RPUSHX",
            b"SADD",
            b"SREM",
            b"ZREM",
        ]
        .into_iter()
        .any(is)
            && rest.len() >= 2)
        || (is(b"ZADD") && rest.len() >= 3)
        || string_write
        || bitmap_write
        || list_pop
        || list_edit
        || (is(b"HDEL") && rest.len() >= 2)
        || ([
            b"HSETNX".as_slice(),
            b"HINCRBY",
            b"HINCRBYFLOAT",
            b"ZINCRBY",
        ]
        .into_iter()
        .any(is)
            && rest.len() == 3)
        || ((is(b"HSET") || is(b"HMSET")) && rest.len() >= 3 && !rest.len().is_multiple_of(2))
    {
        (false, 1)
    } else {
        return Ok(Err("command is not allowed in this script"));
    };
    if !read && read_only {
        return Ok(Err("command is not allowed in this script"));
    }
    if rest
        .iter()
        .step_by(if alternating_keys { 2 } else { 1 })
        .take(key_count)
        .any(|key| keys.binary_search(&key.as_slice()).is_err())
    {
        return Ok(Err("script accessed an undeclared key"));
    }
    let refs: Vec<_> = argv.iter().map(Vec::as_slice).collect();
    let args = Args::Borrowed(&refs);
    if !crate::acl::current_allowed(args) {
        return Ok(Err("ACL denied script command"));
    }
    if ldb::current().is_some_and(|driver| driver.aborted()) {
        return Ok(Err("Lua debugging aborted"));
    }
    if turn.cancelled() || !read && !turn.start_write() {
        return Ok(Err("Script killed by user with SCRIPT KILL..."));
    }
    let mut reply = Vec::new();
    let result = if string_write {
        crate::commands::lua_string_write(store, args, &mut reply)
    } else if bitmap_write {
        crate::commands::lua_setbit(store, args, &mut reply)
    } else if sorted_read || collection_read || list_pop || list_edit {
        let mut command = [0; 32];
        let name = engine::command_word(verb, &mut command).expect("admitted collection command");
        if list_pop {
            crate::commands::lua_list_pop(store, name, args, &mut reply, inner)
        } else if list_edit {
            crate::commands::lua_list_edit(store, name, args, &mut reply, inner)
        } else if sorted_read {
            crate::commands::lua_sorted_read(
                store,
                name,
                args,
                &mut reply,
                inner,
                MAX_REPLY_FRAME,
                MAX_ARGUMENTS,
            )
        } else {
            crate::commands::lua_collection_read(store, name, args, &mut reply, inner)
        }
    } else {
        // The script's enclosing storage scope owns replication effects, not
        // individual host commands (which are still independently observed).
        engine::execute_version_with::<false>(store, args, &mut reply, inner, |out, read| {
            match read {
                ReadReply::Array(values) => match resp::array_size_version(values, inner) {
                    Ok(size) if size <= MAX_REPLY_FRAME && values.len() < MAX_ARGUMENTS => {
                        resp::append_array(out, values, size, inner);
                    }
                    // Size includes repeated keys and framing. Never build an
                    // oversized intermediate reply, even for repeated large values.
                    _ => resp::error(out, "-ERR script command reply exceeds budget"),
                },
                value => value.append(out, inner),
            }
        })
        .map(|_| ())
    };
    if let Err(error) = result {
        if error.kind() == io::ErrorKind::InvalidInput {
            reply.clear();
            crate::commands::native_error(&mut reply, &error);
        } else {
            return Err(error);
        }
    }
    Ok(Ok(reply))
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

#[cfg(test)]
#[path = "../tests/unit/scripting_cache.rs"]
mod tests;
