//! Connection-local MULTI queue over a single atomic store write set.
use crate::{
    blocking_list::Operation,
    engine::{Engine, execute_version},
    pipeline::{Rows, Staged},
    resp::{self, Args, error},
    resp_codec::RespVersion,
};
use nazo_state::native::RowUse;
use nazo_state::{Change, DatabaseId, EntryRef, KeyWatch, TransactionEdit};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashSet},
    io,
    time::Instant,
};

mod scope;
#[cfg(all(test, feature = "replication"))]
#[path = "../tests/support/transaction/test_support.rs"]
pub(crate) mod test_support;
#[cfg(feature = "search")]
pub(super) use scope::ScopeRows;

const QUEUE_BYTES: usize = crate::limits::MAX_FRAME;

#[derive(Default)]
pub(super) struct Transaction {
    commands: Vec<Command>,
    bytes: usize,
    poisoned: bool,
    #[cfg(feature = "lua")]
    lua_cluster_admitted: bool,
    client: Option<std::sync::Arc<crate::client::Record>>,
    tracking: Option<crate::client::tracking::Registration>,
    #[cfg(feature = "replication")]
    write_offset: i64,
}

// WATCH stores physical keys because SELECT outside MULTI does not unwatch.
#[derive(Default)]
pub(super) struct Watches(indexmap::IndexMap<Vec<u8>, KeyWatch>);

// Both EXEC loops filter the previous reply at the next iteration or at exit.
// Only bytes surviving suppression count toward the frame limit.
fn reply_exceeds_limit(state: &crate::client::ReplyState, out: &[u8], start: usize) -> bool {
    out.len() > resp::MAX_FRAME && (state.enabled() || start > resp::MAX_FRAME)
}

impl Watches {
    fn changed_at(&self, at: Instant) -> bool {
        self.0.values().any(|token| !token.unchanged_at(at))
    }

    fn pending(&self, id: u64, args: Args<'_>) -> Vec<Vec<u8>> {
        let db = DatabaseId(id);
        let keys = args.tail(1);
        let mut pending = Vec::<Vec<u8>>::new();
        // Only a large incoming batch needs a scratch index. Existing registrations
        // are indexed by physical key across WATCH calls and database changes.
        let mut seen = (keys.len() > nazo_state::MAX_WRITE_KEYS).then(HashSet::new);
        for key in keys {
            db.with_key(key, |physical| {
                if self.0.contains_key(physical) {
                    return;
                }
                let unique = match &mut seen {
                    Some(seen) => seen.insert(key),
                    None => !pending.iter().any(|k| k == physical),
                };
                if unique {
                    pending.push(physical.to_vec());
                }
            });
        }
        pending
    }

    fn lock_keys<'a>(&'a self, physical: &[&'a [u8]]) -> Vec<&'a [u8]> {
        // Command rows keep their indices. Watch registrations are already unique.
        let mut locked = physical.to_vec();
        let extra = self.0.keys().map(Vec::as_slice);
        if physical.len() > 1 && physical.len() + self.0.len() > nazo_state::MAX_WRITE_KEYS {
            let planned: HashSet<_> = physical.iter().copied().collect();
            locked.extend(extra.filter(|key| !planned.contains(key)));
        } else {
            locked.extend(extra.filter(|key| !physical.contains(key)));
        }
        locked
    }

    pub(super) fn register(&mut self, db: &impl Engine, id: u64, args: Args<'_>) -> io::Result<()> {
        let pending = self.pending(id, args);

        let refs: Vec<_> = pending.iter().map(Vec::as_slice).collect();
        let tokens = db.watch_keys(&refs)?;
        self.0.extend(pending.into_iter().zip(tokens));
        Ok(())
    }
}

struct KeyPlan<'a> {
    qualified: Vec<(u64, &'a [u8])>,
    declarations: Vec<Declaration<'a>>,
    query_scope: bool,
    blocking: Vec<(usize, u64, Result<Operation, &'static str>)>,
}

struct LockedAttempt<'a> {
    selected: u64,
    reply: Vec<u8>,
    replies: crate::client::ReplyState,
    pause: crate::client::pause::Pending,
    delayed: Vec<(usize, Args<'a>, bool)>,
}

impl<'a> LockedAttempt<'a> {
    fn new(
        selected: u64,
        replies: crate::client::ReplyState,
        waiters: &crate::session::Waiters,
        count: usize,
    ) -> Self {
        let mut reply = Vec::new();
        let pause = waiters.clients.pause_snapshot();
        if replies.enabled() {
            reply.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', count as i64));
        }
        Self {
            selected,
            reply,
            replies,
            pause,
            delayed: Vec::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_locked(
        &mut self,
        transaction: &'a Transaction,
        db: &impl Engine,
        waiters: &crate::session::Waiters,
        ver: RespVersion,
        qualified: &[(u64, &[u8])],
        keys: &[&[u8]],
        blocking: &[(usize, u64, Result<Operation, &'static str>)],
        #[cfg(feature = "lua")] invocation: &io::Result<Option<crate::scripting::Invocation<'_>>>,
        #[cfg(feature = "lua")] scripts: Option<&crate::scripting::ExecCache<'_>>,
        mut rows: AtomicRows<'_>,
    ) -> io::Result<(Vec<TransactionEdit>, Vec<usize>)> {
        let at = rows.at;
        let mut blocking = blocking.iter().map(|(_, _, op)| op);
        let mut current = self.selected;
        let mut range = rows.select_database(qualified, current);
        let mut reply_start = self.reply.len();
        for command in &transaction.commands {
            self.replies.filter(&mut self.reply, reply_start);
            reply_start = self.reply.len();
            let args = command.args();
            if !crate::acl::current_multi(args, &mut self.reply) {
                continue;
            }
            let monitor = crate::client::monitor::Command::enter(args, current);
            if self.replies.command(args, &mut self.reply) {
                continue;
            }
            if crate::client::pause::control(args)
                && self.pause.command(args, db.command_time(), &mut self.reply)
            {
                continue;
            }
            #[cfg(feature = "replication")]
            let replica_control = matches!(command.keys, Keys::Replica);
            #[cfg(not(feature = "replication"))]
            let replica_control = false;
            if replica_control || client_control(args) || crate::persistence::deferred(args) {
                self.delayed
                    .push((self.reply.len(), args, self.replies.enabled()));
                continue;
            }
            if args.at(0).eq_ignore_ascii_case(b"CONFIG")
                && waiters
                    .config
                    .command(db, waiters, args, ver, &mut self.reply)?
            {
                continue;
            }
            match command.keys {
                Keys::Select => {
                    match selected_database(args, waiters) {
                        Ok(id) => {
                            current = id;
                            monitor.database(id);
                            range = rows.select_database(qualified, id);
                            self.reply.extend_from_slice(resp::OK);
                        }
                        Err(reason) => error(&mut self.reply, reason),
                    }
                    continue;
                }
                Keys::Transfer => {
                    rows.execute_transfer(args, current, waiters, qualified, &mut self.reply)?;
                    continue;
                }
                _ => {}
            }
            let keys = &keys[range.clone()];
            if transaction.execute_session_command(args, waiters, &mut self.reply) {
                continue;
            }
            #[cfg(feature = "lua")]
            if let Keys::Script(control) = command.keys {
                scripts.expect("planned script cache").control(
                    control,
                    waiters,
                    args,
                    &mut self.reply,
                )?;
                if reply_exceeds_limit(&self.replies, &self.reply, reply_start) {
                    return Err(io::Error::other("transaction result exceeds service limit"));
                }
                continue;
            }
            #[cfg(feature = "lua")]
            if let Keys::FunctionRead(read) = command.keys {
                read.queued(
                    waiters,
                    args,
                    ver,
                    invocation,
                    &mut self.reply,
                    transaction.lua_cluster_admitted && current == 0,
                )?;
                if reply_exceeds_limit(&self.replies, &self.reply, reply_start) {
                    return Err(io::Error::other("transaction result exceeds service limit"));
                }
                continue;
            }
            #[cfg(feature = "lua")]
            if matches!(command.keys, Keys::Eval | Keys::Fcall) {
                let script_keys = crate::pipeline::ScriptKeys::queued(args, None);
                let staged = Staged::new(keys, &mut rows)
                    .with_transaction_config(db, waiters)
                    .with_script_keys(script_keys.as_ref())
                    .with_script_database(current);
                let indexed = |key: &[u8]| {
                    DatabaseId(current).with_key(key, |physical| db.search_matches(physical))
                };
                if matches!(command.keys, Keys::Fcall) {
                    crate::scripting::queued_fcall(
                        &staged,
                        waiters,
                        ver,
                        args,
                        &mut self.reply,
                        indexed,
                        invocation,
                        transaction.lua_cluster_admitted && current == 0,
                        None,
                    )?;
                } else {
                    crate::scripting::queued_eval(
                        &staged,
                        waiters,
                        crate::scripting::QueuedEval {
                            cache: scripts.expect("planned script cache").view(),
                            version: ver,
                            cluster_routed: transaction.lua_cluster_admitted && current == 0,
                        },
                        args,
                        &mut self.reply,
                        indexed,
                        None,
                    )?;
                }
                if reply_exceeds_limit(&self.replies, &self.reply, reply_start) {
                    return Err(io::Error::other("transaction result exceeds service limit"));
                }
                continue;
            }
            let close = if matches!(command.keys, Keys::BlockingList) {
                match blocking.next().expect("planned blocking operation") {
                    Ok(op) => op.immediate(
                        args,
                        keys,
                        &mut rows,
                        (at, db.memory_view(), db.lazy_expiry_enabled()),
                        ver,
                        &mut self.reply,
                    )?,
                    Err(reason) => error(&mut self.reply, reason),
                }
                false
            } else {
                command.execute_staged(
                    db,
                    waiters,
                    ver,
                    keys,
                    &mut rows,
                    &mut self.reply,
                    reply_start,
                )?
            };
            if close || reply_exceeds_limit(&self.replies, &self.reply, reply_start) {
                return Err(io::Error::other("transaction result exceeds service limit"));
            }
        }
        self.replies.filter(&mut self.reply, reply_start);
        self.selected = current;
        Ok((rows.finish_edits(), rows.list_pushes))
    }
}

struct Command {
    data: Vec<u8>,
    spans: Vec<(usize, usize)>,
    keys: Keys,
}

enum Keys {
    Scope,
    #[cfg(feature = "lua")]
    Eval,
    #[cfg(feature = "lua")]
    Fcall,
    #[cfg(feature = "lua")]
    Script(crate::scripting::Control),
    #[cfg(feature = "lua")]
    FunctionRead(crate::scripting::FunctionRead),
    #[cfg(feature = "lua")]
    FunctionWrite(crate::scripting::FunctionWrite),
    // Discovers index and document keys, never arbitrary Set payloads.
    DocumentQuery,
    HashImport,
    #[cfg(feature = "replication")]
    Replica,
    Select,
    Transfer,

    None,
    Stateless,
    One(usize),
    All,
    Alternating,
    CountedPairs,
    SetMove,
    Members(usize),
    Fields(usize),
    PagedSequence,
    Scores(usize),
    PurgeFields,
    Intersection,
    Metadata,
    Remove,
    Deadline,
    ReadBytes,
    Store {
        only_if_absent: bool,
    },
    Counted,
    Bitmap,
    #[cfg(any(feature = "json", feature = "timeseries"))]
    Triples,
    Pair,
    Geo,
    #[cfg(feature = "timeseries")]
    Numbered,
    SketchMerge,
    #[cfg(feature = "json")]
    AllButLast,
    BlockingList,
    Streams,
}

impl Keys {
    // Once a hash is proven to survive all edits, these operations need
    // only its type and metadata. SET NX cannot replace a live hash.
    fn accepts_field_overlay(&self) -> bool {
        matches!(
            self,
            Self::Metadata
                | Self::ReadBytes
                | Self::Store {
                    only_if_absent: true
                }
        )
    }
}

#[cfg(feature = "lua")]
pub(super) fn script_requires_scope(args: Args<'_>) -> bool {
    let mut word = [0; 32];
    let Some(name) = crate::engine::command_word(args.at(0), &mut word) else {
        return true;
    };
    if name == b"MOVE"
        || (name == b"COPY"
            && args
                .tail(3)
                .any(|argument| argument.eq_ignore_ascii_case(b"DB")))
    {
        return true;
    }
    matches!(
        plan_word(args, name, &mut false),
        Err(_) | Ok(Keys::Scope | Keys::DocumentQuery | Keys::Eval | Keys::Fcall)
    )
}

#[cfg(feature = "lua")]
pub(super) fn script_scope_supports(args: Args<'_>, name: &[u8]) -> bool {
    // These existing EXEC classes use only declared rows and have bounded
    // replies or effects in the native handler. Do not equate all fixed-key
    // commands with this guarantee: a single key can entail unbounded work.
    let mut bounded_handler = false;
    let Ok(keys) = plan_word(args, name, &mut bounded_handler) else {
        return false;
    };
    bounded_handler
        || matches!(
            keys,
            Keys::Stateless
                | Keys::Metadata
                | Keys::ReadBytes
                | Keys::Remove
                | Keys::Deadline
                | Keys::Alternating
                | Keys::Store { .. }
                | Keys::DocumentQuery
        )
}

fn plan(a: Args<'_>) -> Result<Keys, &'static str> {
    // Queue-time checks only choose the locked keys and enforce arity.
    // Options, value types and execution semantics stay in the ordinary
    // command evaluator and can fail independently in the EXEC reply.
    let mut word = [0; 32];
    let name =
        crate::engine::command_word(a.at(0), &mut word).ok_or("command not supported in MULTI")?;
    plan_word(a, name, &mut false)
}

fn plan_word(a: Args<'_>, name: &[u8], bounded_handler: &mut bool) -> Result<Keys, &'static str> {
    let n = a.len();
    if matches!(
        name,
        b"OBJECT" | b"MEMORY" | b"SLOWLOG" | b"LATENCY" | b"HOTKEYS"
    ) {
        let Some((command, row)) = crate::commands::acl_metadata(a) else {
            return Err("wrong number of arguments");
        };
        let arity = row.arity;
        if !command.contains('|')
            || (arity > 0 && n != arity as usize)
            || (arity < 0 && n < arity.unsigned_abs() as usize)
        {
            return Err("wrong number of arguments");
        }
        return Ok(
            if (name == b"OBJECT" && !a.at(1).eq_ignore_ascii_case(b"HELP"))
                || (name == b"MEMORY" && a.at(1).eq_ignore_ascii_case(b"USAGE"))
            {
                Keys::One(2)
            } else if name == b"MEMORY"
                && (a.at(1).eq_ignore_ascii_case(b"STATS")
                    || a.at(1).eq_ignore_ascii_case(b"DOCTOR"))
            {
                Keys::Scope
            } else {
                Keys::None
            },
        );
    }
    if name == b"BLESS" {
        *bounded_handler = a.get(1).is_some_and(|sub| {
            [b"GET".as_slice(), b"SET", b"CLEAR", b"SCAN"]
                .iter()
                .any(|verb| sub.eq_ignore_ascii_case(verb))
        });
        return if !crate::commands::bless::valid_arity(a) {
            Err("wrong number of arguments")
        } else if a
            .get(1)
            .is_some_and(|sub| sub.eq_ignore_ascii_case(b"SCAN"))
        {
            Ok(Keys::Scope)
        } else if a.len() >= 3 {
            Ok(Keys::One(2))
        } else {
            Ok(Keys::None)
        };
    }
    if crate::search::is_command(name) {
        return crate::search::valid_queue_arity(a)
            .then_some(
                if matches!(
                    crate::search::canonical_command(name),
                    b"FT.SEARCH"
                        | b"FT.AGGREGATE"
                        | b"FT.CURSOR"
                        | b"FT.HYBRID"
                        | b"FT.GET"
                        | b"FT.ADD"
                        | b"FT.SAFEADD"
                        | b"FT.MGET"
                        | b"FT.DEL"
                        | b"FT.TAGVALS"
                        | b"FT.DICTADD"
                        | b"FT.DICTDEL"
                        | b"FT.DICTDUMP"
                        | b"FT.SPELLCHECK"
                        | b"FT.SYNDUMP"
                        | b"FT.ALIASLIST"
                        | b"FT.INFO"
                        | b"FT.PROFILE"
                        | b"FT.EXPLAIN"
                        | b"FT.EXPLAINCLI"
                        | b"FT.ALIASADD"
                        | b"FT.ALIASDEL"
                        | b"FT.ALIASUPDATE"
                        | b"FT._LIST"
                        | b"FT.SYNADD"
                        | b"FT.CREATE"
                        | b"FT.ALTER"
                        | b"FT.DROP"
                        | b"FT.DROPINDEX"
                        | b"FT.SYNUPDATE"
                ) {
                    Keys::DocumentQuery
                } else {
                    Keys::Scope
                },
            )
            .ok_or("wrong number of arguments");
    }
    if name == b"CLIENT"
        && a.get(1).is_some_and(|sub| {
            [
                b"TRACKING".as_slice(),
                b"CACHING",
                b"GETREDIR",
                b"TRACKINGINFO",
            ]
            .iter()
            .any(|v| sub.eq_ignore_ascii_case(v))
        })
    {
        let sub = a.at(1);
        let valid = if sub.eq_ignore_ascii_case(b"TRACKING") {
            n >= 3
        } else if sub.eq_ignore_ascii_case(b"CACHING") {
            n == 3
        } else {
            n == 2
        };
        return valid
            .then_some(Keys::Scope)
            .ok_or("wrong number of arguments");
    }
    #[cfg(feature = "lua")]
    if let Some(control) = crate::scripting::Control::parse(a) {
        return if control.arity_error(n).is_none() {
            Ok(Keys::Script(control))
        } else {
            Err("wrong number of arguments")
        };
    }
    #[cfg(feature = "lua")]
    if let Some(read) = crate::scripting::FunctionRead::parse(a) {
        return if read.arity_error(n).is_none() {
            Ok(Keys::FunctionRead(read))
        } else {
            Err("wrong number of arguments")
        };
    }
    #[cfg(feature = "lua")]
    if let Some(write) = crate::scripting::FunctionWrite::parse(a) {
        return Ok(Keys::FunctionWrite(write));
    }
    let one = Keys::One(1);
    // Although these share the declared-row transaction, not every handler
    // currently honors the script work and reply budget. Keep the capability
    // with the existing plan arm, rather than asking a second router about it.
    let mut bounded = |args| {
        *bounded_handler = true;
        args
    };
    let (keys, valid) = match name {
        b"PUBLISH" | b"SPUBLISH" => bounded((Keys::Scope, n == 3)),
        b"SUBSCRIBE" | b"PSUBSCRIBE" | b"SSUBSCRIBE" | b"PUBSUB" => (Keys::Scope, n >= 2),
        b"UNSUBSCRIBE" | b"PUNSUBSCRIBE" | b"SUNSUBSCRIBE" => (Keys::Scope, true),
        #[cfg(feature = "search")]
        b"FT.SUGADD" => bounded((one, (4..=7).contains(&n))),
        #[cfg(feature = "search")]
        b"FT.SUGGET" => bounded((one, (3..=10).contains(&n))),
        #[cfg(feature = "search")]
        b"FT.SUGDEL" => bounded((one, n == 3)),
        #[cfg(feature = "search")]
        b"FT.SUGLEN" => bounded((one, n == 2)),
        #[cfg(feature = "lua")]
        b"EVAL" | b"EVAL_RO" | b"EVALSHA" | b"EVALSHA_RO" => (Keys::Eval, n >= 3),
        #[cfg(feature = "lua")]
        b"FCALL" | b"FCALL_RO" => (Keys::Fcall, n >= 3),
        b"FLUSHDB" | b"FLUSHALL" => (Keys::Scope, true),
        b"SWAPDB" => (Keys::Scope, n == 3),
        b"SORT" | b"SORT_RO" => bounded((Keys::Scope, n >= 2)),
        b"INCRBYFLOAT" => bounded((one, n == 3)),
        b"INCREX" => bounded((one, n >= 2)),
        b"LCS" => bounded((Keys::Pair, n >= 3)),
        b"SUBSTR" => bounded((one, n == 4)),
        b"ARGET" | b"ARSEEK" => bounded((one, n == 3)),
        b"ARLEN" | b"ARCOUNT" | b"ARNEXT" => bounded((one, n == 2)),
        b"ARGETRANGE" => bounded((one, n == 4)),
        b"ARMGET" | b"ARDEL" | b"ARINSERT" | b"ARLASTITEMS" => bounded((one, n >= 3)),
        b"ARSET" | b"ARMSET" | b"ARDELRANGE" | b"ARRING" => bounded((one, n >= 4)),
        b"ARSCAN" => bounded((one, n >= 4)),
        b"AROP" => bounded((one, n >= 5)),
        b"ARGREP" => bounded((one, n >= 6)),
        b"ARINFO" => bounded((one, n >= 2)),
        b"SPOP" => bounded((
            Keys::Members(if n == 3 {
                std::str::from_utf8(a.at(2))
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(usize::MAX)
            } else {
                1
            }),
            n == 2 || n == 3,
        )),
        b"SRANDMEMBER" => bounded((one, n == 2 || n == 3)),
        b"HRANDFIELD" => bounded((Keys::PurgeFields, (2..=4).contains(&n))),
        b"ZRANDMEMBER" => bounded((one, (2..=4).contains(&n))),
        b"HSCAN" => bounded((Keys::Fields(0), n >= 3)),
        b"SSCAN" | b"ZSCAN" => bounded((one, n >= 3)),
        b"BITOP" => bounded((Keys::Bitmap, n >= 4)),
        b"BITROAROP" if crate::replay::replaying() => (Keys::Bitmap, n >= 4),
        b"BITCONVERT" if crate::replay::replaying() => (one, n == 2),
        b"BITFIELD" | b"BITFIELD_RO" => bounded((one, n >= 2)),
        b"BITCOUNT" => bounded((one, matches!(n, 2 | 4 | 5))),
        b"BITRANGEINTARRAY" => bounded((one, n >= 4)),
        b"BITPOS" => bounded((one, (3..=6).contains(&n))),
        b"GEOADD" => bounded((one, n >= 5)),
        b"GEOPOS" | b"GEOHASH" => bounded((one, n >= 2)),
        b"GEODIST" => bounded((one, n == 4 || n == 5)),
        b"GEOSEARCH" => bounded((one, n >= 7)),
        b"GEOSEARCHSTORE" => bounded((Keys::Pair, n >= 8)),
        b"GEORADIUS" | b"GEORADIUS_RO" => bounded((Keys::Geo, n >= 6)),
        b"GEORADIUSBYMEMBER" | b"GEORADIUSBYMEMBER_RO" => bounded((Keys::Geo, n >= 5)),
        b"PFADD" => bounded((one, n >= 2)),
        b"PFDEBUG" => (Keys::One(2), n == 3),
        b"MIGRATE" => (Keys::Scope, n >= 6),
        b"TRIMSLOTS" => (Keys::Scope, n >= 5),
        b"PFCOUNT" | b"PFMERGE" => bounded((Keys::All, n >= 2)),
        b"ZINCRBY" => bounded((Keys::Scores(1), n == 4)),
        b"ZCARD" => bounded((Keys::Scores(0), n == 2)),
        b"ZSCORE" => bounded((Keys::Scores(0), n == 3)),
        b"ZREM" => bounded((Keys::Scores(n.saturating_sub(2)), n >= 3)),
        b"ZCOUNT" => bounded((one, n == 4)),
        b"ZLEXCOUNT" | b"ZREMRANGEBYSCORE" | b"ZREMRANGEBYLEX" | b"ZREMRANGEBYRANK" => {
            bounded((one, n == 4))
        }
        b"ZMSCORE" => bounded((Keys::Scores(0), n >= 3)),
        b"ZRANK" | b"ZREVRANK" => bounded((Keys::Scores(0), n == 3 || n == 4)),
        b"ZPOPMIN" | b"ZPOPMAX" => bounded((
            Keys::Scores(if n == 2 {
                1
            } else {
                a.get(2)
                    .and_then(|v| std::str::from_utf8(v).ok()?.parse().ok())
                    .unwrap_or(usize::MAX)
            }),
            n == 2 || n == 3,
        )),
        b"ZRANGE" | b"ZREVRANGE" | b"ZRANGEBYSCORE" | b"ZREVRANGEBYSCORE" => {
            bounded((Keys::Scores(0), n >= 4))
        }
        b"ZRANGEBYLEX" | b"ZREVRANGEBYLEX" => bounded((Keys::Scores(0), n >= 4)),
        b"SMOVE" => bounded((Keys::SetMove, n == 4)),
        b"ZRANGESTORE" => bounded((Keys::Pair, n >= 5)),
        b"ZMOVE" => bounded((Keys::Pair, n >= 4)),
        b"ZMOVEMEMBER" => bounded((Keys::Pair, n >= 6)),
        b"ZMPOP" => bounded((Keys::Counted, n >= 4)),
        b"SMISMEMBER" => bounded((Keys::Members(0), n >= 3)),
        b"SINTER" => bounded((Keys::Intersection, n >= 2)),
        b"SUNION" | b"SDIFF" => bounded((Keys::All, n >= 2)),
        b"SINTERSTORE" | b"SUNIONSTORE" | b"SDIFFSTORE" => bounded((Keys::All, n >= 3)),
        b"SINTERCARD" | b"SUNIONCARD" | b"SDIFFCARD" => bounded((Keys::Counted, n >= 3)),
        b"ZUNION" | b"ZINTER" | b"ZDIFF" | b"ZINTERCARD" => bounded((Keys::Counted, n >= 3)),
        b"ZUNIONSTORE" | b"ZINTERSTORE" | b"ZDIFFSTORE" => bounded((Keys::SketchMerge, n >= 4)),
        b"HIMPORT" => (Keys::HashImport, n >= 2),
        b"HSTRLEN" | b"HGET" | b"HEXISTS" => bounded((Keys::Fields(1), n == 3)),
        b"HLEN" | b"HGETALL" | b"HKEYS" | b"HVALS" => bounded((Keys::Fields(0), n == 2)),
        b"HMGET" | b"HDEL" => bounded((Keys::Fields(n.saturating_sub(2)), n >= 3)),
        b"HSETNX" | b"HINCRBY" | b"HINCRBYFLOAT" => bounded((Keys::Fields(1), n == 4)),
        b"HEXPIRE" | b"HPEXPIRE" | b"HEXPIREAT" | b"HPEXPIREAT" | b"HSETEX" => {
            bounded((Keys::Fields(n), n >= 6))
        }
        b"SEXPIRE" | b"SPEXPIRE" | b"SEXPIREAT" | b"SPEXPIREAT" => {
            bounded((Keys::Members(n), n >= 6))
        }
        b"STTL" | b"SPTTL" | b"SEXPIRETIME" | b"SPEXPIRETIME" | b"SPERSIST" => {
            bounded((Keys::Members(n), n >= 5))
        }
        b"SADDEX" => bounded((Keys::Members(n), n >= 5)),
        b"HTTL" | b"HPTTL" | b"HEXPIRETIME" | b"HPEXPIRETIME" | b"HPERSIST" | b"HGETEX"
        | b"HGETDEL" => bounded((Keys::Fields(n), n >= 5)),
        b"LSET" | b"LRANGE" => bounded((Keys::PagedSequence, n == 4)),
        b"LINDEX" => bounded((Keys::PagedSequence, n == 3)),
        b"LTRIM" | b"LREM" => bounded((one, n == 4)),
        b"LPOS" => bounded((one, n >= 3)),
        b"LINSERT" => bounded((Keys::PagedSequence, n == 5)),
        b"LPOP" | b"RPOP" => bounded((
            if n == 2 { Keys::PagedSequence } else { one },
            n == 2 || n == 3,
        )),
        b"DELEX" => bounded((one, n >= 2)),
        b"DIGEST" => bounded((one, n == 2)),
        #[cfg(feature = "replication")]
        b"REPLICAOF" | b"SLAVEOF" => (Keys::Replica, n == 3),
        b"CONFIG" => (Keys::None, n >= 2),
        b"CLIENT" | b"ACL" => (Keys::Scope, n >= 2),
        #[cfg(feature = "cluster")]
        b"CLUSTER" => (Keys::Scope, n >= 2),
        b"AUTH" => (Keys::Scope, n == 2 || n == 3),
        b"HELLO" => (Keys::Scope, n >= 1),
        #[cfg(feature = "replication")]
        b"REPLCONF" => (Keys::Scope, n >= 1),
        #[cfg(feature = "cluster")]
        b"ASKING" | b"READONLY" | b"READWRITE" => (Keys::Scope, n == 1),
        b"ECHO" => (Keys::Stateless, n == 2),
        b"MONITOR" => (Keys::None, n == 1),
        b"LOLWUT" => (Keys::None, n >= 1),
        b"COMMAND" => (Keys::None, n >= 1),
        b"INFO" => (Keys::Scope, n >= 1),
        #[cfg(feature = "replication")]
        b"FAILOVER" => (Keys::Scope, n >= 1),
        #[cfg(all(feature = "search", feature = "cluster"))]
        b"SEARCH.CLUSTERINFO" | b"SEARCH.CLUSTERREFRESH" => (Keys::Scope, n >= 1),
        #[cfg(feature = "timeseries")]
        b"TIMESERIES.CLUSTERSET" | b"TIMESERIES.REFRESHCLUSTER" => (Keys::Scope, n >= 1),
        b"PFSELFTEST" => (Keys::None, n == 1),
        b"ROLE" => (Keys::Scope, n == 1),
        b"DBSIZE" | b"RANDOMKEY" => bounded((Keys::Scope, n == 1)),
        b"KEYS" => bounded((Keys::Scope, n == 2)),
        b"SCAN" => bounded((Keys::Scope, n >= 2)),
        b"BGSAVE" | b"BGREWRITEAOF" | b"LASTSAVE" | b"BACKUP" | b"MODULE" => (Keys::Scope, true),
        b"UNWATCH" => (Keys::None, n == 1),
        b"RENAME" | b"RENAMENX" | b"MOVE" => bounded((Keys::Transfer, n == 3)),
        b"COPY" => bounded((Keys::Transfer, n >= 3)),
        b"SELECT" => (Keys::Select, n == 2),
        #[cfg(feature = "json")]
        b"JSON.MSET" => bounded((Keys::Triples, n >= 4 && (n - 1).is_multiple_of(3))),
        #[cfg(feature = "json")]
        b"JSON.DEBUG" => bounded((if n >= 3 { Keys::One(2) } else { Keys::None }, n >= 2)),
        #[cfg(feature = "json")]
        b"JSON.MGET" => bounded((Keys::AllButLast, n >= 3)),
        #[cfg(feature = "json")]
        b"JSON.MERGE" => bounded((one, n >= 4)),
        #[cfg(feature = "json")]
        b"JSON.SET" => bounded((one, n >= 4)),
        #[cfg(feature = "json")]
        b"JSON.OBJKEYS" => bounded((one, n >= 2)),
        #[cfg(feature = "json")]
        b"JSON.RESP" => bounded((one, n >= 2)),
        #[cfg(feature = "json")]
        b"JSON.ARRINDEX" => bounded((one, n >= 4)),
        #[cfg(feature = "json")]
        b"JSON.CLEAR" => bounded((one, n >= 2)),
        #[cfg(feature = "json")]
        b"JSON.ARRPOP" => bounded((one, n >= 2)),
        #[cfg(feature = "json")]
        b"JSON.TOGGLE" => bounded((one, n == 3)),
        #[cfg(feature = "json")]
        b"JSON.STRAPPEND" => bounded((one, n >= 3)),
        #[cfg(feature = "json")]
        b"JSON.ARRAPPEND" => bounded((one, n >= 4)),
        #[cfg(feature = "json")]
        b"JSON.ARRTRIM" | b"JSON.ARRINSERT" => bounded((one, n >= 5)),
        #[cfg(feature = "json")]
        b"JSON.NUMINCRBY" | b"JSON.NUMMULTBY" | b"JSON.NUMPOWBY" => bounded((one, n == 4)),
        #[cfg(feature = "json")]
        b"JSON.GET" | b"JSON.TYPE" | b"JSON.ARRLEN" | b"JSON.STRLEN" | b"JSON.OBJLEN" => {
            bounded((one, n >= 2))
        }
        #[cfg(feature = "json")]
        b"JSON.DEL" | b"JSON.FORGET" => bounded((one, n >= 2)),
        b"WAIT" => (Keys::None, n == 3),
        b"WAITAOF" => (Keys::None, n == 4),
        b"TIME" => (Keys::Stateless, n == 1),
        b"PING" => (Keys::Stateless, true),
        b"DEL" | b"UNLINK" => (Keys::Remove, n >= 2),
        b"EXISTS" | b"MGET" => (Keys::Metadata, n >= 2),
        b"TOUCH" => bounded((Keys::All, n >= 2)),
        b"BZPOPMIN" | b"BZPOPMAX" => bounded((Keys::BlockingList, n >= 3)),
        b"BZMOVE" => bounded((Keys::BlockingList, n >= 5)),
        b"BZMPOP" => bounded((Keys::BlockingList, n >= 5)),
        b"LMPOP" => bounded((Keys::BlockingList, n >= 4)),
        b"BLPOP" | b"BRPOP" => bounded((Keys::BlockingList, n >= 3)),
        b"BLMOVE" => bounded((Keys::BlockingList, n == 6)),
        b"LMOVE" => bounded((Keys::BlockingList, n == 5)),
        b"LMOVEM" => bounded((Keys::BlockingList, n >= 5)),
        b"BLMOVEM" => bounded((Keys::BlockingList, n >= 6)),
        b"BRPOPLPUSH" => bounded((Keys::BlockingList, n == 4)),
        b"RPOPLPUSH" => bounded((Keys::BlockingList, n == 3)),
        b"BLMPOP" => bounded((Keys::BlockingList, n >= 5)),
        b"MSETEX" => bounded((Keys::CountedPairs, n >= 4)),
        b"MSET" | b"MSETNX" => (Keys::Alternating, n >= 3 && !n.is_multiple_of(2)),
        b"TTL" | b"PTTL" | b"TYPE" => (Keys::Metadata, n == 2),
        b"SCARD" | b"SMEMBERS" => bounded((Keys::Members(0), n == 2)),
        b"SISMEMBER" => bounded((Keys::Members(0), n == 3)),
        b"GET" | b"STRLEN" => (Keys::ReadBytes, n == 2),
        b"GETRANGE" => (Keys::ReadBytes, n == 4),
        b"GETBIT" => (Keys::ReadBytes, n == 3),
        b"INCR" | b"DECR" | b"GETDEL" => bounded((one, n == 2)),
        b"LLEN" | b"XLEN" => bounded((Keys::PagedSequence, n == 2)),
        #[cfg(feature = "vector")]
        b"VCARD" | b"VDIM" => bounded((one, n == 2)),
        b"INCRBY" | b"DECRBY" | b"GETSET" | b"SETNX" | b"APPEND" => bounded((one, n == 3)),
        #[cfg(feature = "vector")]
        b"VREM" => bounded((one, n == 3)),
        b"SETEX" | b"PSETEX" | b"SETRANGE" | b"SETBIT" => bounded((one, n == 4)),
        b"SET" => (
            Keys::Store {
                only_if_absent: n == 4 && a.at(3).eq_ignore_ascii_case(b"NX"),
            },
            n >= 3,
        ),
        b"SADD" | b"SREM" => bounded((Keys::Members(n.saturating_sub(2)), n >= 3)),
        b"LPUSH" | b"RPUSH" | b"LPUSHX" | b"RPUSHX" => bounded((Keys::PagedSequence, n >= 3)),
        b"XDEL" => bounded((Keys::PagedSequence, n >= 3)),
        b"HSET" | b"HMSET" => bounded((
            Keys::Fields((n / 2).saturating_sub(1)),
            n >= 4 && n.is_multiple_of(2),
        )),
        b"ZADD" => bounded((Keys::Scores(n / 2), n >= 4)),
        b"XRANGE" | b"XREVRANGE" => bounded((Keys::PagedSequence, n >= 4)),

        b"PERSIST" => (Keys::Deadline, n == 2),
        b"DUMP" => bounded((one, n == 2)),
        b"EXPIRETIME" | b"PEXPIRETIME" => bounded((one, n == 2)),
        b"GETEX" => bounded((one, n >= 2)),
        b"RESTORE" => bounded((one, n >= 4)),
        b"RESTORE-ASKING" => (one, n >= 4),
        b"EXPIRE" | b"PEXPIRE"
            if n >= 3
                && std::str::from_utf8(a.at(2))
                    .ok()
                    .and_then(|s| s.parse::<i64>().ok())
                    .is_some_and(|v| v > 0) =>
        {
            bounded((Keys::Deadline, true))
        }
        b"EXPIRE" | b"PEXPIRE" | b"EXPIREAT" | b"PEXPIREAT" => bounded((one, n >= 3)),
        #[cfg(feature = "vector")]
        b"VADD" => bounded((one, n >= 5)),
        #[cfg(feature = "vector")]
        b"VSIM" => bounded((one, n >= 4)),
        #[cfg(feature = "vector")]
        b"VINFO" => bounded((one, n == 2)),
        #[cfg(feature = "vector")]
        b"VISMEMBER" => bounded((one, n == 3)),
        #[cfg(feature = "vector")]
        b"VGETATTR" => bounded((one, n == 3)),
        #[cfg(feature = "vector")]
        b"VSETATTR" => bounded((one, n == 4)),
        #[cfg(feature = "vector")]
        b"VEMB" => bounded((one, n >= 3)),
        #[cfg(feature = "vector")]
        b"VLINKS" => bounded((one, n == 3 || n == 4)),
        #[cfg(feature = "vector")]
        b"VRANDMEMBER" => bounded((one, n == 2 || n == 3)),
        #[cfg(feature = "vector")]
        b"VRANGE" => bounded((one, n >= 4)),
        b"XADD" => bounded((
            if n >= 5 && (a.at(2) == b"*" || a.at(2).first().is_some_and(u8::is_ascii_digit)) {
                Keys::PagedSequence
            } else {
                one
            },
            n >= 5,
        )),
        b"XREAD" => bounded((Keys::Streams, n >= 4)),
        b"XREADGROUP" => bounded((Keys::Streams, n >= 7)),
        b"XTRIM" => bounded((
            if !(2..n).any(|i| {
                a.at(i).eq_ignore_ascii_case(b"ACKED") || a.at(i).eq_ignore_ascii_case(b"DELREF")
            }) {
                Keys::PagedSequence
            } else {
                one
            },
            n >= 4,
        )),
        #[cfg(feature = "probabilistic")]
        b"BF.RESERVE" => bounded((one, n >= 4)),
        #[cfg(feature = "probabilistic")]
        b"BF.EXISTS" | b"CF.EXISTS" | b"CF.COUNT" => bounded((one, n == 3)),
        #[cfg(feature = "probabilistic")]
        b"BF.ADD" => bounded((one, n == 3)),
        #[cfg(feature = "probabilistic")]
        b"CF.ADD" | b"CF.ADDNX" | b"CF.DEL" => bounded((one, n == 3)),
        #[cfg(feature = "probabilistic")]
        b"BF.SCANDUMP" | b"CF.SCANDUMP" => bounded((one, n == 3)),
        #[cfg(feature = "probabilistic")]
        b"BF.MEXISTS" | b"CF.MEXISTS" | b"CMS.QUERY" | b"TOPK.QUERY" | b"TOPK.COUNT" => {
            bounded((one, n >= 3))
        }
        #[cfg(feature = "probabilistic")]
        b"BF.MADD" => bounded((one, n >= 3)),
        #[cfg(feature = "probabilistic")]
        b"TOPK.ADD" => bounded((one, n >= 3)),
        #[cfg(feature = "probabilistic")]
        b"BF.INSERT" => bounded((one, n >= 4)),
        #[cfg(feature = "probabilistic")]
        b"CF.INSERT" | b"CF.INSERTNX" => bounded((one, n >= 4)),
        #[cfg(feature = "probabilistic")]
        b"BF.INFO" => bounded((one, n == 2 || n == 3)),
        #[cfg(feature = "probabilistic")]
        b"BF.CARD" | b"BF.DEBUG" => bounded((one, n == 2)),
        #[cfg(feature = "probabilistic")]
        b"CF.DEBUG" | b"CF.INFO" | b"CF.COMPACT" => bounded((one, n == 2)),
        #[cfg(feature = "probabilistic")]
        b"CMS.INFO" => bounded((one, n == 2)),
        #[cfg(feature = "probabilistic")]
        b"TOPK.INFO" => bounded((one, n == 2)),
        #[cfg(feature = "probabilistic")]
        b"BF.LOADCHUNK" | b"CF.LOADCHUNK" => bounded((one, n == 4)),
        #[cfg(feature = "probabilistic")]
        b"CF.RESERVE" => bounded((one, n >= 3)),
        #[cfg(feature = "probabilistic")]
        b"TOPK.RESERVE" => bounded((one, n >= 3)),
        #[cfg(feature = "probabilistic")]
        b"CMS.INITBYDIM" | b"CMS.INITBYPROB" => bounded((one, n == 4 || n == 6)),
        #[cfg(feature = "probabilistic")]
        b"CMS.INCRBY" => bounded((one, n >= 4 && n.is_multiple_of(2))),
        #[cfg(feature = "probabilistic")]
        b"TOPK.INCRBY" => bounded((one, n >= 4 && n.is_multiple_of(2))),
        #[cfg(feature = "probabilistic")]
        b"TOPK._ADD_SEEDED" if crate::replay::replaying() => (one, n >= 4),
        #[cfg(feature = "probabilistic")]
        b"TOPK._INCRBY_SEEDED" if crate::replay::replaying() => {
            (one, n >= 5 && !n.is_multiple_of(2))
        }
        #[cfg(feature = "probabilistic")]
        b"CMS.MERGE" => bounded((Keys::SketchMerge, n >= 4)),
        #[cfg(feature = "probabilistic")]
        b"TDIGEST.MERGE" => bounded((Keys::SketchMerge, n >= 4)),
        #[cfg(feature = "probabilistic")]
        b"TOPK.LIST" => bounded((one, n == 2 || n == 3)),
        #[cfg(feature = "probabilistic")]
        b"TDIGEST.CREATE" => bounded((one, n == 2 || n == 4)),
        #[cfg(feature = "probabilistic")]
        b"TDIGEST.INFO" | b"TDIGEST.MIN" | b"TDIGEST.MAX" | b"TDIGEST.RESET" => {
            bounded((one, n == 2))
        }
        #[cfg(feature = "probabilistic")]
        b"TDIGEST.ADD" | b"TDIGEST.QUANTILE" | b"TDIGEST.CDF" | b"TDIGEST.RANK"
        | b"TDIGEST.REVRANK" | b"TDIGEST.BYRANK" | b"TDIGEST.BYREVRANK" => bounded((one, n >= 3)),
        #[cfg(feature = "probabilistic")]
        b"TDIGEST.TRIMMED_MEAN" => bounded((one, n == 4)),
        #[cfg(feature = "timeseries")]
        b"TS.READ" => bounded((one, n >= 3)),
        #[cfg(feature = "timeseries")]
        b"TS.QUERYINDEX" | b"TS.QUERYLABELS" => bounded((Keys::Scope, n >= 2)),
        #[cfg(feature = "timeseries")]
        b"TS.MGET" => bounded((Keys::Scope, n >= 3)),
        #[cfg(feature = "timeseries")]
        b"TS.MRANGE" | b"TS.MREVRANGE" => bounded((Keys::Scope, n >= 5)),
        #[cfg(feature = "timeseries")]
        b"TS.NRANGE" | b"TS.NREVRANGE" => bounded((Keys::Numbered, n >= 5)),
        #[cfg(feature = "timeseries")]
        b"TS.CREATERULE" => bounded((Keys::Pair, n == 6 || n == 7)),
        #[cfg(feature = "timeseries")]
        b"TS.DELETERULE" => bounded((Keys::Pair, n == 3)),
        #[cfg(feature = "timeseries")]
        b"TS.MADD" => bounded((Keys::Triples, n >= 4 && (n - 1).is_multiple_of(3))),
        #[cfg(feature = "timeseries")]
        b"TS.GET" if n == 2 || n == 3 && a.at(2).eq_ignore_ascii_case(b"LATEST") => {
            bounded((one, true))
        }
        #[cfg(feature = "timeseries")]
        b"TS.CREATE" | b"TS.ALTER" => bounded((one, n >= 2)),
        #[cfg(feature = "timeseries")]
        b"TS.GET" => (one, n >= 2),
        #[cfg(feature = "timeseries")]
        b"TS.INFO" => bounded((one, n >= 2)),
        #[cfg(feature = "timeseries")]
        b"TS.INCRBY" | b"TS.DECRBY" => bounded((one, n >= 3)),
        #[cfg(feature = "timeseries")]
        b"TS.ADD" | b"TS.DEL" => bounded((one, n >= 4)),
        #[cfg(feature = "timeseries")]
        b"TS.RANGE" | b"TS.REVRANGE" => bounded((one, n >= 4)),
        b"XSETID" => bounded((one, n >= 3)),
        b"XCFGSET" => bounded((one, n >= 2)),
        b"XIDMPRECORD" => bounded((one, n == 5)),
        b"XACK" => bounded((one, n >= 4)),
        b"XNACK" => bounded((one, n >= 7)),
        b"XACKDEL" => bounded((one, n >= 6)),
        b"XDELEX" => bounded((one, n >= 5)),
        b"XPENDING" => bounded((one, n == 3 || (6..=9).contains(&n))),
        b"XCLAIM" | b"XAUTOCLAIM" => bounded((one, n >= 6)),
        b"XINFO" => {
            let subcommand = a.get(1).unwrap_or_default();
            let valid = if subcommand.eq_ignore_ascii_case(b"GROUPS") {
                n == 3
            } else if subcommand.eq_ignore_ascii_case(b"CONSUMERS") {
                n == 4
            } else if subcommand.eq_ignore_ascii_case(b"STREAM") {
                n >= 3
            } else if subcommand.eq_ignore_ascii_case(b"HELP") {
                return Ok(Keys::None);
            } else {
                return Err("stream info subcommand not supported in MULTI");
            };
            bounded((Keys::One(2), valid))
        }
        b"XGROUP" => {
            let subcommand = a.get(1).unwrap_or_default();
            let n_valid = if subcommand.eq_ignore_ascii_case(b"CREATE")
                || subcommand.eq_ignore_ascii_case(b"SETID")
            {
                n >= 5
            } else if subcommand.eq_ignore_ascii_case(b"HELP") {
                return Ok(Keys::None);
            } else if subcommand.eq_ignore_ascii_case(b"DESTROY") {
                n == 4
            } else if subcommand.eq_ignore_ascii_case(b"CREATECONSUMER")
                || subcommand.eq_ignore_ascii_case(b"DELCONSUMER")
            {
                n == 5
            } else {
                return Err("stream group subcommand not supported in MULTI");
            };
            bounded((Keys::One(2), n_valid))
        }
        _ => return Err("command not supported in MULTI"),
    };
    valid.then_some(keys).ok_or("wrong number of arguments")
}

#[cfg(feature = "timeseries")]
fn missing_compaction_target(
    qualified: &[(u64, &[u8])],
    original: &[Option<EntryRef<'_, [u8]>>],
) -> io::Result<Option<(u64, Vec<u8>)>> {
    for ((db, _), entry) in qualified.iter().zip(original) {
        let Some(row) = entry else { continue };
        for dest in nazo_state::native::timeseries::TimeSeries::related(row.value)? {
            if qualified.binary_search(&(*db, dest)).is_err() {
                return Ok(Some((*db, dest.to_vec())));
            }
        }
    }
    Ok(None)
}

impl Transaction {
    /// Only the TCP EXEC path can mark its aggregate topology check as passed.
    #[cfg(feature = "lua")]
    pub(super) fn admit_cluster_lua(&mut self, admitted: bool) {
        self.lua_cluster_admitted = admitted;
    }

    fn apply_deferred(
        &self,
        db: &impl Engine,
        waiters: &crate::session::Waiters,
        ver: RespVersion,
        delayed: Vec<(usize, Args<'_>, bool)>,
        reply: &mut Vec<u8>,
    ) -> io::Result<()> {
        let mut controls = Vec::with_capacity(delayed.len());
        let deferred_jobs = crate::persistence::Batch::enter();
        for (at, args, emit) in delayed {
            let mut control_reply = Vec::new();
            if client_control(args) {
                let current = self
                    .client
                    .clone()
                    .unwrap_or_else(|| crate::client::Record::new(-1));
                waiters.clients.command(&current, args, &mut control_reply);
            } else if crate::persistence::deferred(args) {
                if !waiters
                    .persistence
                    .command(db, waiters, args, ver, &mut control_reply)?
                {
                    waiters
                        .config
                        .command(db, waiters, args, ver, &mut control_reply)?;
                }
            } else {
                #[cfg(feature = "replication")]
                waiters.follower.command(args, &mut control_reply);
            }
            controls.push((at, emit, control_reply));
        }
        for (at, emit, control_reply) in controls.into_iter().rev() {
            if emit {
                reply.splice(at..at, control_reply);
            }
        }
        drop(deferred_jobs);
        Ok(())
    }

    fn plan_keys<'a>(
        &'a self,
        connection_db: u64,
        waiters: &crate::session::Waiters,
        mut qualified: Vec<(u64, &'a [u8])>,
    ) -> KeyPlan<'a> {
        let mut query_scope = false;
        // Keep each declaration tied to the same parsed SELECT / ACL decision
        // as lock acquisition, including identical names in different DBs.
        let mut declarations = Vec::new();
        let has_members = self.commands.iter().any(|cmd| {
            matches!(
                cmd.keys,
                Keys::Members(_)
                    | Keys::PagedSequence
                    | Keys::Scores(_)
                    | Keys::Fields(_)
                    | Keys::PurgeFields
                    | Keys::SetMove
                    | Keys::Intersection
                    | Keys::Store { .. }
                    | Keys::Remove
                    | Keys::Metadata
                    | Keys::ReadBytes
            )
        });
        let mut selected = connection_db;
        let mut blocking = Vec::new();
        // An invalid queued SELECT is an execution-time error. Later commands
        // retain the previous DB. Compute the same route before taking locks.
        for (i, command) in self.commands.iter().enumerate() {
            let args = command.args();
            if !crate::acl::current_allowed(args) {
                continue;
            }
            let start = qualified.len();
            match command.keys {
                Keys::Select => {
                    let selected_id = selected_database(args, waiters);
                    if let Ok(id) = selected_id {
                        selected = id;
                    }
                }
                Keys::Transfer => {
                    if let Ok(op) = crate::transfer::Transfer::parse(
                        args,
                        selected,
                        waiters.databases,
                        waiters.cluster_mode(),
                    ) {
                        qualified.extend([op.source, op.destination]);
                    }
                }
                Keys::DocumentQuery => query_scope = true,
                #[cfg(feature = "lua")]
                Keys::Eval | Keys::Fcall => {
                    if let Ok(count) = crate::scripting::eval_key_count(args) {
                        qualified.extend(args.tail(3).take(count).map(|key| (selected, key)));
                    }
                }
                Keys::None | Keys::Stateless | Keys::HashImport | Keys::Scope => {}
                #[cfg(feature = "lua")]
                Keys::Script(_) | Keys::FunctionRead(_) | Keys::FunctionWrite(_) => {}
                #[cfg(feature = "replication")]
                Keys::Replica => {}
                Keys::SketchMerge => {
                    qualified.push((selected, args.at(1)));
                    if let Ok(n) = crate::commands::integer::<usize>(args.at(2))
                        && n <= args.len().saturating_sub(3)
                    {
                        qualified.extend(args.tail(3).take(n).map(|k| (selected, k)));
                    }
                }
                #[cfg(feature = "timeseries")]
                Keys::Numbered => {
                    if let Ok(n) = crate::commands::integer::<usize>(args.at(1))
                        && n <= args.len().saturating_sub(4)
                    {
                        qualified.extend(args.tail(2).take(n).map(|k| (selected, k)));
                    }
                }
                Keys::Pair => qualified.extend(args.tail(1).take(2).map(|key| (selected, key))),
                Keys::Geo => {
                    qualified.push((selected, args.at(1)));
                    if let Some(target) = crate::commands::geo::destination(args.at(0), args) {
                        qualified.push((selected, target));
                    }
                }
                Keys::Members(_)
                | Keys::PagedSequence
                | Keys::Scores(_)
                | Keys::Fields(_)
                | Keys::PurgeFields
                | Keys::Deadline
                | Keys::Store { .. }
                | Keys::ReadBytes => qualified.push((selected, args.at(1))),
                Keys::One(index) => qualified.push((selected, args.at(index))),
                Keys::Metadata | Keys::Remove | Keys::Intersection | Keys::All => {
                    qualified.extend(args.tail(1).map(|key| (selected, key)))
                }
                #[cfg(feature = "json")]
                Keys::AllButLast => {
                    qualified.extend(args.tail(1).take(args.len() - 2).map(|key| (selected, key)))
                }
                #[cfg(any(feature = "json", feature = "timeseries"))]
                Keys::Triples => {
                    qualified.extend(args.tail(1).step_by(3).map(|key| (selected, key)))
                }
                Keys::Bitmap => qualified.extend(args.tail(2).map(|key| (selected, key))),
                Keys::SetMove => qualified.extend(args.tail(1).take(2).map(|k| (selected, k))),
                Keys::Counted => {
                    use nazo_state::Codec;
                    if let Ok(n) = nazo_state::DecimalI64::decode(args.at(1))
                        && n > 0
                    {
                        qualified.extend(args.tail(2).take(n as usize).map(|k| (selected, k)));
                    }
                }
                Keys::CountedPairs => {
                    if let Ok(n) = crate::engine::multi_set::count(args) {
                        qualified
                            .extend(args.tail(2).step_by(2).take(n).map(|key| (selected, key)));
                    }
                }
                Keys::Alternating => {
                    qualified.extend(args.tail(1).step_by(2).map(|key| (selected, key)));
                }

                Keys::Streams => {
                    if args.at(0).eq_ignore_ascii_case(b"XREAD") {
                        if let Ok(req) = crate::commands::PlainRead::parse(args) {
                            qualified.extend(req.keys.into_iter().map(|key| (selected, key)));
                        }
                    } else if let Ok(req) = crate::commands::groups::Read::parse(args) {
                        qualified.extend(req.keys().map(|key| (selected, key)));
                    }
                }
                Keys::BlockingList => blocking.push((i, selected, Operation::parse(args))),
            }
            if has_members {
                declarations.extend(qualified[start..].iter().map(|&id| (id, &command.keys)));
            }
        }
        KeyPlan {
            qualified,
            declarations,
            query_scope,
            blocking,
        }
    }

    fn execute_session_command(
        &self,
        args: Args<'_>,
        waiters: &crate::session::Waiters,
        reply: &mut Vec<u8>,
    ) -> bool {
        if crate::acknowledgement::is_wait(args.at(0)) {
            self.wait(args, waiters, reply);
        } else if args.at(0).eq_ignore_ascii_case(b"UNWATCH") {
            reply.extend_from_slice(resp::OK);
        } else {
            return false;
        }
        true
    }

    fn wait(&self, args: Args<'_>, _waiters: &crate::session::Waiters, reply: &mut Vec<u8>) {
        crate::acknowledgement::wait(
            args,
            false,
            #[cfg(feature = "replication")]
            Some(_waiters.primary.clone()),
            #[cfg(feature = "replication")]
            self.write_offset,
            reply,
        );
    }

    pub(super) fn prepare_tracking(
        &mut self,
        hub: &std::sync::Arc<crate::client::tracking::Hub>,
        db: &impl Engine,
    ) -> io::Result<()> {
        if self.tracking.is_none() {
            self.tracking = Some(hub.ensure(db)?);
        }
        Ok(())
    }

    pub(super) fn set_client(
        &mut self,
        client: std::sync::Arc<crate::client::Record>,
        #[cfg(feature = "replication")] write_offset: i64,
    ) {
        self.client = Some(client);
        // WAIT inside EXEC observes the connection's last completed write.
        // Current children are published only when this EXEC commits.
        #[cfg(feature = "replication")]
        {
            self.write_offset = write_offset;
        }
    }
    #[cfg(feature = "cluster")]
    pub(crate) fn route_keys(&self) -> crate::cluster::RouteKeys<'_> {
        let mut keys = crate::cluster::RouteKeys::empty();
        for command in &self.commands {
            keys.append(crate::cluster::RouteKeys::command(command.args()));
        }
        keys
    }

    pub(super) fn controls_pause(&self) -> bool {
        self.commands.iter().any(|command| {
            crate::client::pause::control(command.args())
                || crate::hash_slot::changes_slots(command.args())
                || crate::client::pause::changes_replication_role(command.args().at(0))
        })
    }
    pub(super) fn writes(&self) -> bool {
        self.commands
            .iter()
            .any(|command| crate::commands::replica_write(command.args()))
    }
    pub(super) fn deny_oom(
        &self,
        #[cfg_attr(not(feature = "lua"), allow(unused_variables))] db: &impl Engine,
        #[cfg_attr(not(feature = "lua"), allow(unused_variables))]
        waiters: &crate::session::Waiters,
    ) -> io::Result<bool> {
        for command in &self.commands {
            if crate::memory_controls::deny_oom(command.args()) {
                return Ok(true);
            }
            #[cfg(feature = "lua")]
            if crate::scripting::command_denies_oom(db, waiters, command.args())? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub(super) fn poison(&mut self) {
        self.poisoned = true;
    }
    pub(super) fn queue(&mut self, args: Args<'_>, out: &mut Vec<u8>) {
        let metadata = crate::commands::acl_metadata(args);
        if metadata
            .as_ref()
            .is_some_and(|(_, row)| row.details().flags().contains(&"no_multi"))
        {
            self.poisoned = true;
            resp::error(out, "-ERR Command not allowed inside a transaction");
            return;
        }
        if crate::persistence::is_command(args.at(0)) && !crate::persistence::valid_arity(args, out)
        {
            self.poisoned = true;
            return;
        }
        if args.at(0).eq_ignore_ascii_case(b"PUBSUB")
            && !crate::session::pubsub::validate_introspection(args, out)
        {
            self.poisoned = true;
            return;
        }
        if crate::client::pause::control(args)
            && ((args.at(1).eq_ignore_ascii_case(b"PAUSE") && args.len() < 3)
                || (args.at(1).eq_ignore_ascii_case(b"UNPAUSE") && args.len() != 2))
        {
            self.poisoned = true;
            resp::wrong_arity(
                out,
                if args.at(1).eq_ignore_ascii_case(b"PAUSE") {
                    b"client|pause"
                } else {
                    b"client|unpause"
                },
            );
            return;
        }
        if args.at(0).eq_ignore_ascii_case(b"CLIENT")
            && args
                .get(1)
                .is_some_and(|sub| sub.eq_ignore_ascii_case(b"REPLY"))
            && args.len() != 3
        {
            self.poisoned = true;
            resp::wrong_arity(out, b"client|reply");
            return;
        }
        if args.at(0).eq_ignore_ascii_case(b"HIMPORT") && !crate::himport::validate(args, out) {
            self.poisoned = true;
            return;
        }
        if let Err(error) = crate::commands::check_stream_arity(args) {
            self.poisoned = true;
            crate::commands::native_error(out, &error);
            return;
        }
        if !crate::commands::validate_builtin_help(args, out) {
            self.poisoned = true;
            return;
        }
        if [
            b"OBJECT".as_slice(),
            b"MEMORY",
            b"SLOWLOG",
            b"LATENCY",
            b"HOTKEYS",
        ]
        .iter()
        .any(|family| args.at(0).eq_ignore_ascii_case(family))
            && !crate::diagnostics::admit(args, out)
        {
            self.poisoned = true;
            return;
        }
        if args.at(0).eq_ignore_ascii_case(b"COMMAND") && args.len() > 1 {
            let metadata = crate::commands::acl_metadata(args);
            if metadata
                .as_ref()
                .is_none_or(|(name, _)| !name.contains('|'))
            {
                self.poisoned = true;
                resp::unknown_command(out, args);
                return;
            }
            let (name, row) = metadata.unwrap();
            let arity = row.arity;
            if (arity > 0 && args.len() != arity as usize)
                || (arity < 0 && args.len() < arity.unsigned_abs() as usize)
            {
                self.poisoned = true;
                resp::wrong_arity(out, name.as_bytes());
                return;
            }
        }
        if [
            b"ACL".as_slice(),
            b"CLIENT",
            #[cfg(feature = "cluster")]
            b"CLUSTER",
        ]
        .iter()
        .any(|family| args.at(0).eq_ignore_ascii_case(family))
            && !crate::commands::validate_family(args, out)
        {
            self.poisoned = true;
            return;
        }
        #[cfg(feature = "lua")]
        if let Some(name) = crate::scripting::Control::parse(args)
            .and_then(|control| control.arity_error(args.len()))
            .or_else(|| crate::scripting::FunctionRead::parse(args)?.arity_error(args.len()))
            .or_else(|| crate::scripting::FunctionWrite::parse(args)?.arity_error(args.len()))
        {
            self.poisoned = true;
            resp::wrong_arity(out, name);
            return;
        }
        let Ok(keys) = plan(args).inspect_err(|reason| {
            self.poisoned = true;
            if *reason == "wrong number of arguments" {
                if crate::search::is_command(args.at(0)) {
                    crate::search::wrong_arity(args, out);
                } else {
                    resp::wrong_arity(out, args.at(0));
                }
            } else if metadata.is_none() {
                resp::unknown_command(out, args);
            } else {
                out.extend_from_slice(b"-ERR ");
                error(out, reason);
            }
        }) else {
            return;
        };
        let len = args.tail(0).map(<[u8]>::len).sum::<usize>();
        // Account for all copied bytes and argument metadata, including empties.
        let footprint = len + args.len() * size_of::<(usize, usize)>() + size_of::<Command>();
        if self.bytes.saturating_add(footprint) > QUEUE_BYTES {
            self.poisoned = true;
            error(out, "-ERR transaction queue limit exceeded");
            return;
        }
        let mut command = Command {
            data: Vec::with_capacity(len),
            spans: Vec::with_capacity(args.len()),
            keys,
        };
        for arg in args.tail(0) {
            let from = command.data.len();
            command.data.extend_from_slice(arg);
            command.spans.push((from, command.data.len()));
        }
        self.bytes += footprint;
        self.commands.push(command);
        out.extend_from_slice(b"+QUEUED\r\n");
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute(
        self,
        db: &impl Engine,
        connection_db: &mut u64,
        fieldsets: &mut crate::himport::Fieldsets,
        connection_replies: &mut crate::client::ReplyState,
        connection: &mut crate::session::controls::Controls<'_>,
        watches: Option<&Watches>,
        waiters: &crate::session::Waiters,
        subscriptions: &mut crate::session::pubsub::Context<'_, '_>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let reply_start = out.len();
        let result = self.execute_inner(
            db,
            connection_db,
            fieldsets,
            connection_replies,
            connection,
            watches,
            waiters,
            subscriptions,
            out,
        );
        if result.is_err() {
            out.truncate(reply_start);
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_inner(
        self,
        db: &impl Engine,
        connection_db: &mut u64,
        fieldsets: &mut crate::himport::Fieldsets,
        connection_replies: &mut crate::client::ReplyState,
        connection: &mut crate::session::controls::Controls<'_>,
        watches: Option<&Watches>,
        waiters: &crate::session::Waiters,
        subscriptions: &mut crate::session::pubsub::Context<'_, '_>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let _capture = nazo_state::AccessSnapshot::enter();
        let ver = connection.version();
        if self.poisoned {
            if connection_replies.enabled() {
                error(
                    out,
                    "-EXECABORT Transaction discarded because of previous errors.",
                );
            }
            return Ok(());
        }
        #[cfg(feature = "replication")]
        let replication_scope = crate::replay::replaying() || waiters.primary.active();
        #[cfg(not(feature = "replication"))]
        let replication_scope = crate::replay::replaying();
        #[cfg(all(feature = "lua", feature = "search"))]
        let mut has_script = false;
        let whole_scope = replication_scope
            || self.commands.iter().any(|command| {
                #[cfg(all(feature = "lua", feature = "search"))]
                if matches!(command.keys, Keys::Eval | Keys::Fcall) {
                    has_script = true;
                    if crate::search::script_catalog_present(db) {
                        return true;
                    }
                }
                // A dynamic script command can be a database-wide time-series
                // projection. Enter the existing scope before running the VM;
                // never replay a script after it has observed or changed data.
                #[cfg(feature = "lua")]
                if matches!(command.keys, Keys::Eval | Keys::Fcall) {
                    return true;
                }
                #[cfg(feature = "lua")]
                if matches!(command.keys, Keys::FunctionWrite(_)) {
                    return true;
                }
                matches!(command.keys, Keys::HashImport | Keys::Scope)
                    || crate::persistence::deferred(command.args())
            });

        // Lazily loading the catalog and reserving its owner must precede
        // storage locks, as for standalone FCALL. Surface a failed admission
        // only if an actual FCALL child runs after WATCH and ACL checks.
        #[cfg(all(feature = "lua", feature = "replication"))]
        let _apply = (!crate::replay::replaying()
            && self.commands.iter().any(|command| {
                matches!(
                    command.keys,
                    Keys::Eval | Keys::Fcall | Keys::FunctionRead(_) | Keys::FunctionWrite(_)
                )
            }))
        .then(|| waiters.follower.lua_apply());
        #[cfg(feature = "lua")]
        let (scripts, worker) = {
            let mut cache_use = None;
            let mut calls_function = false;
            for command in &self.commands {
                match command.keys {
                    Keys::Eval => {
                        cache_use.get_or_insert(false);
                    }
                    Keys::Script(control) => {
                        if control.writes() {
                            cache_use = Some(true);
                        } else {
                            cache_use.get_or_insert(false);
                        }
                    }
                    Keys::FunctionWrite(_) => {
                        calls_function |= crate::scripting::unavailable_for_function(
                            waiters,
                            command.args(),
                            self.lua_cluster_admitted,
                        )
                        .is_none();
                    }
                    Keys::FunctionRead(read) if read.needs_owner() => {
                        calls_function |= (whole_scope
                            || crate::acl::current_allowed(command.args()))
                            && crate::scripting::unavailable_for_function(
                                waiters,
                                command.args(),
                                self.lua_cluster_admitted,
                            )
                            .is_none();
                    }
                    Keys::Fcall if !calls_function => {
                        calls_function = (whole_scope
                            || crate::acl::current_allowed(command.args()))
                            && crate::scripting::eval_key_count(command.args()).is_ok()
                            && crate::scripting::unavailable_for_function(
                                waiters,
                                command.args(),
                                self.lua_cluster_admitted,
                            )
                            .is_none();
                    }
                    _ => {}
                }
            }
            let scripts = cache_use
                .map(|writes| waiters.scripts.stage(writes))
                .transpose()?;
            let worker = calls_function
                .then(|| waiters.functions.worker(db))
                .transpose();
            (scripts, worker)
        };
        #[cfg(feature = "lua")]
        let invocation = match &worker {
            Ok(worker) => Ok(worker.as_ref().and_then(|worker| worker.reserve().ok())),
            Err(error) => Err(io::Error::other(error.to_string())),
        };
        if whole_scope {
            return self.execute_scoped(
                &[],
                0,
                db,
                scope::ConnectionState {
                    connection_db,
                    fieldsets,
                    connection_replies,
                },
                connection,
                watches,
                waiters,
                subscriptions,
                #[cfg(feature = "lua")]
                &invocation,
                #[cfg(feature = "lua")]
                scripts,
                #[cfg(all(feature = "lua", feature = "replication"))]
                _apply,
                out,
            );
        }
        let script_needs_search = || {
            #[cfg(all(feature = "lua", feature = "search"))]
            {
                has_script && crate::search::script_catalog_present(db)
            }
            #[cfg(not(all(feature = "lua", feature = "search")))]
            {
                false
            }
        };
        #[cfg(feature = "timeseries")]
        let mut discovered = Vec::<(u64, Vec<u8>)>::new();
        #[cfg(feature = "timeseries")]
        let has_series = self.commands.iter().any(|cmd| {
            cmd.args()
                .at(0)
                .get(..3)
                .is_some_and(|p| p.eq_ignore_ascii_case(b"TS."))
        });

        #[cfg_attr(
            not(feature = "timeseries"),
            expect(
                clippy::never_loop,
                reason = "only compaction can discover additional transaction keys"
            )
        )]
        loop {
            #[cfg(feature = "timeseries")]
            let mut missing = None;
            #[cfg(feature = "timeseries")]
            let qualified = discovered
                .iter()
                .map(|(id, key)| (*id, key.as_slice()))
                .collect();
            #[cfg(not(feature = "timeseries"))]
            let qualified = Vec::new();
            let KeyPlan {
                mut qualified,
                mut declarations,
                query_scope,
                blocking,
            } = self.plan_keys(*connection_db, waiters, qualified);
            for (i, db, op) in &blocking {
                if let Ok(op) = op {
                    qualified.extend(op.declare(self.commands[*i].args()).map(|key| (*db, key)));
                }
            }
            if !blocking.is_empty() {
                declarations.clear();
            }
            qualified.sort_unstable();
            qualified.dedup();
            let keys: Vec<_> = qualified.iter().map(|&(_, key)| key).collect();
            let mut attempt = LockedAttempt::new(
                *connection_db,
                *connection_replies,
                waiters,
                self.commands.len(),
            );
            let mut needs_scope = false;
            let mut commit = |physical: &[&[u8]]| {
                let locked;
                let physical = if let Some(watches) = watches {
                    locked = watches.lock_keys(physical);
                    &locked[..]
                } else {
                    physical
                };
                if query_scope
                    || script_needs_search()
                    || physical.iter().any(|key| db.search_matches(key))
                {
                    needs_scope = true;
                    return Ok((false, Vec::new()));
                }
                let _tracking = crate::client::tracking::atomic();
                let mut run = |original: &[Option<EntryRef<'_, [u8]>>],
                               expired: u64,
                               set: Option<&dyn nazo_state::native::SetBackend>|
                 -> io::Result<_> {
                    if script_needs_search() || physical.iter().any(|key| db.search_matches(key)) {
                        needs_scope = true;
                        return Ok((
                            (0..original.len()).map(|_| Change::Keep.into()).collect(),
                            (false, Vec::new()),
                        ));
                    }
                    let at = Instant::now();
                    // All watched keys, including those in other DBs and not
                    // mentioned by any queued command, are locked here.
                    if watches.is_some_and(|w| w.changed_at(at)) {
                        return Ok((
                            (0..original.len()).map(|_| Change::Keep.into()).collect(),
                            (false, Vec::new()),
                        ));
                    }
                    // Discover compaction destinations under the source locks,
                    // before any queued command has observable effects.
                    #[cfg(feature = "timeseries")]
                    if has_series {
                        missing = missing_compaction_target(&qualified, original)?;
                        if missing.is_some() {
                            return Ok((
                                (0..original.len()).map(|_| Change::Keep.into()).collect(),
                                (false, Vec::new()),
                            ));
                        }
                    }
                    let mut rows = AtomicRows::new(original, at)
                        .with_expired(expired)
                        .with_tracking(&keys);
                    rows.members = set;
                    let (edits, pushes) = attempt.execute_locked(
                        &self,
                        db,
                        waiters,
                        ver,
                        &qualified,
                        &keys,
                        &blocking,
                        #[cfg(feature = "lua")]
                        &invocation,
                        #[cfg(feature = "lua")]
                        scripts.as_ref(),
                        rows,
                    )?;
                    Ok((edits, (true, pushes)))
                };
                let mut staged_result = None;
                if !keys.is_empty()
                    && !physical.iter().any(|key| db.search_matches(key))
                    && let Some(backend) = db.set_backend()
                    && let Some((member_keys, bound)) =
                        member_plan(&declarations, &qualified, backend.stages_deadlines())
                    && let Some(result) = backend.stage_set(
                        nazo_state::native::SetPlan {
                            resident_only: false,
                            millis: &|| {
                                if !db.lazy_expiry_enabled() {
                                    return 0;
                                }
                                crate::engine::clock()
                                    .sample_at(crate::command_clock::now())
                                    .and_then(|(w, _)| w.duration_since(std::time::UNIX_EPOCH).ok())
                                    .map_or(u64::MAX, |t| t.as_millis() as u64)
                            },
                            member_keys: &member_keys,
                            physical,
                            logical: &keys,
                            bound,
                            changed: |key| {
                                crate::client::tracking::prepare_change(key, false).commit()
                            },
                            published: crate::client::tracking::published,
                        },
                        &mut |overlay, original| {
                            let (edits, result) = run(original, 0, Some(overlay))?;
                            staged_result = Some(result);
                            Ok(edits)
                        },
                    )
                {
                    return result.map(|_| staged_result.expect("staged transaction executed"));
                }
                // Wide transactions cannot use the bounded owned-row API.
                // No command has run if the resident overlay declined.
                if physical.len() > nazo_state::MAX_WRITE_KEYS {
                    needs_scope = true;
                    return Ok((false, Vec::new()));
                }
                db.commit_observed(physical, |original, expired| run(original, expired, None))
            };
            let (committed, mut list_pushes) = match (qualified.first(), qualified.last()) {
                (Some(&(first, _)), Some(&(last, _))) if first != last => {
                    let physical: Vec<_> = qualified
                        .iter()
                        .map(|&(db, key)| DatabaseId(db).with_key(key, |key| key.to_vec()))
                        .collect();
                    let refs: Vec<_> = physical.iter().map(Vec::as_slice).collect();
                    commit(&refs)?
                }
                _ => DatabaseId(qualified.first().map_or(*connection_db, |p| p.0))
                    .with_keys(&keys, commit)?,
            };
            if needs_scope {
                let mut candidates = Vec::new();
                let mut limit = 0;
                if !script_needs_search()
                    && let Some((roles, bound)) = member_plan(&declarations, &qualified, true)
                {
                    limit = bound;
                    for (&(id, k), role) in qualified.iter().zip(roles) {
                        if role != RowUse::Bytes {
                            candidates.push((DatabaseId(id).with_key(k, |k| k.to_vec()), role));
                        }
                    }
                    candidates.sort_unstable_by(|a, b| a.0.cmp(&b.0));
                }
                return self.execute_scoped(
                    &candidates,
                    limit,
                    db,
                    scope::ConnectionState {
                        connection_db,
                        fieldsets,
                        connection_replies,
                    },
                    connection,
                    watches,
                    waiters,
                    subscriptions,
                    #[cfg(feature = "lua")]
                    &invocation,
                    #[cfg(feature = "lua")]
                    scripts,
                    #[cfg(all(feature = "lua", feature = "replication"))]
                    _apply,
                    out,
                );
            }
            #[cfg(feature = "timeseries")]
            if let Some(key) = missing {
                discovered.push(key);
                continue;
            }
            #[cfg(feature = "lua")]
            if committed && let Some(scripts) = scripts {
                scripts.publish(db)?;
            }
            #[cfg(all(feature = "lua", feature = "replication"))]
            drop(_apply);
            if committed {
                waiters.clients.publish_pause(db, attempt.pause);
                self.apply_deferred(db, waiters, ver, attempt.delayed, &mut attempt.reply)?;
                *connection_db = attempt.selected;
                *connection_replies = attempt.replies;
                // Wake only after the one atomic store operation has returned.
                // A later staged pop/delete may have consumed the list already;
                // the broker always rechecks availability before serving.
                list_pushes.sort_unstable();
                list_pushes.dedup();
                for index in list_pushes {
                    waiters
                        .lists
                        .pushed(DatabaseId(qualified[index].0), keys[index]);
                }
                out.extend_from_slice(&attempt.reply);
            } else if connection_replies.enabled() {
                out.extend_from_slice(match ver {
                    RespVersion::Resp2 => b"*-1\r\n",
                    RespVersion::Resp3 => b"_\r\n",
                });
            }
            return Ok(());
        }
    }
}

fn client_control(args: Args<'_>) -> bool {
    args.at(0).eq_ignore_ascii_case(b"CLIENT")
        && args
            .get(1)
            .is_some_and(|sub| sub.eq_ignore_ascii_case(b"KILL"))
}

// The queue's key declaration is the authority for the view a command needs.
// Do not speculate or retry a command after any of its effects have run.
type Declaration<'a> = ((u64, &'a [u8]), &'a Keys);
fn member_plan(
    declarations: &[Declaration<'_>],
    keys: &[(u64, &[u8])],
    can_renew: bool,
) -> Option<(smallvec::SmallVec<[RowUse; 16]>, usize)> {
    if declarations.is_empty() {
        return None;
    }
    use RowUse::*;
    let mut roles = smallvec::SmallVec::<[RowUse; 16]>::from_elem(Value, keys.len());
    let mut bound = 0usize;
    for (key, kind) in declarations {
        let role = &mut roles[keys.binary_search(key).ok()?];
        if matches!(kind, Keys::PagedSequence) {
            bound = bound.checked_add(1)?;
            *role = if matches!(*role, Value | Sequences) {
                Sequences
            } else {
                Bytes
            };
            continue;
        }
        if let Keys::Scores(n) = kind {
            bound = bound.checked_add(*n)?;
            *role = if matches!(*role, Value | Scores) {
                Scores
            } else {
                Bytes
            };
            continue;
        }
        if matches!(kind, Keys::Fields(_) | Keys::PurgeFields) {
            if let Keys::Fields(n) = kind {
                bound = bound.checked_add(*n)?;
            }
            *role = match *role {
                Value | Fields if matches!(kind, Keys::PurgeFields) => PurgeFields,
                Value | Fields => Fields,
                PurgeFields => PurgeFields,
                _ => Bytes,
            };
            continue;
        }
        if kind.accepts_field_overlay() {
            continue;
        }
        if role.uses_fields() || *role == Scores {
            *role = Bytes;
            continue;
        }
        match kind {
            Keys::Members(_) | Keys::SetMove | Keys::Intersection => {
                bound = bound.checked_add(match kind {
                    Keys::Members(n) => *n,
                    Keys::SetMove => 1,
                    _ => 0,
                })?;
                if matches!(*role, Value | MemberOrBytes) {
                    *role = if matches!(kind, Keys::Members(_)) {
                        MemberOrBytes
                    } else {
                        Members
                    };
                }
            }
            Keys::Remove | Keys::Store { .. } => {}
            Keys::Deadline if can_renew => {}
            _ => *role = Bytes,
        }
    }
    // A joint operation needs a consistent view of its inputs. Only build
    // the dependency graph on a conflict. Propagate the raw-byte requirement
    // through that component, never through the rest of EXEC.
    // A field overlay always retains a live base (the edit bound is
    // checked before staging). Metadata, string type checks and SET NX
    // can therefore use its cardinality and deadline in either order.
    for (key, kind) in declarations {
        if !matches!(kind, Keys::Fields(_) | Keys::PurgeFields) && !kind.accepts_field_overlay() {
            let i = keys.binary_search(key).ok()?;
            if ((roles[i].uses_fields() || roles[i] == Scores) && !matches!(kind, Keys::Scores(_)))
                || (roles[i] == Sequences && !matches!(kind, Keys::PagedSequence))
            {
                roles[i] = Bytes
            }
        }
    }
    if declarations.iter().any(|(key, kind)| {
        matches!(kind, Keys::SetMove | Keys::Intersection)
            && keys.binary_search(key).is_ok_and(|i| roles[i] == Bytes)
    }) {
        let mut edges = vec![Vec::new(); keys.len()];
        for args in declarations.chunk_by(|a, b| std::ptr::eq(a.1, b.1)) {
            if matches!(args[0].1, Keys::SetMove | Keys::Intersection) {
                let first = keys.binary_search(&args[0].0).ok()?;
                for (k, _) in &args[1..] {
                    let other = keys.binary_search(k).ok()?;
                    edges[first].push(other);
                    edges[other].push(first);
                }
            }
        }
        let mut pending: Vec<_> = (0..keys.len()).filter(|&i| roles[i] == Bytes).collect();
        while let Some(i) = pending.pop() {
            for &j in &edges[i] {
                if roles[j] != Bytes {
                    roles[j] = Bytes;
                    pending.push(j);
                }
            }
        }
    }
    roles.iter().any(|&r| r != Bytes).then_some((roles, bound))
}

fn selected_database(
    args: Args<'_>,
    waiters: &crate::session::Waiters,
) -> Result<u64, &'static str> {
    if waiters.cluster_mode() {
        crate::hash_slot::select_database(args.at(1)).map(|()| 0)
    } else {
        waiters.databases.select(args.at(1))
    }
}

fn db_range(keys: &[(u64, &[u8])], db: u64) -> std::ops::Range<usize> {
    keys.partition_point(|&(id, _)| id < db)..keys.partition_point(|&(id, _)| id <= db)
}

impl<'a, B: Rows> Staged<'a, B> {
    fn with_transaction_config(
        self,
        db: &'a impl Engine,
        waiters: &crate::session::Waiters,
    ) -> Self {
        self.with_lazy_expiry(db.lazy_expiry_enabled())
            .with_array_config(db.array_config())
            .with_index_state(db)
            .with_memory_view(db.memory_view())
            .with_stream_config(db.stream_config())
            .with_bitmap_roaring(db.bitmap_roaring())
            .with_bitmap_max_bytes(db.bitmap_max_bytes())
            .with_cluster_mode(waiters.cluster_mode())
    }
}

impl Command {
    #[allow(clippy::too_many_arguments)]
    fn execute_staged(
        &self,
        db: &impl Engine,
        waiters: &crate::session::Waiters,
        ver: RespVersion,
        keys: &[&[u8]],
        rows: &mut AtomicRows<'_>,
        reply: &mut Vec<u8>,
        reply_start: usize,
    ) -> io::Result<bool> {
        let rows_members = rows.members;
        self.execute_on(
            &Staged::new(keys, rows)
                .with_set(rows_members)
                .with_transaction_config(db, waiters),
            ver,
            reply,
            reply_start,
        )
    }

    fn execute_on(
        &self,
        db: &impl Engine,
        ver: RespVersion,
        reply: &mut Vec<u8>,
        reply_start: usize,
    ) -> io::Result<bool> {
        match execute_version(db, self.args(), reply, ver) {
            Err(e)
                if matches!(self.keys, Keys::ReadBytes)
                    && e.kind() == io::ErrorKind::InvalidInput =>
            {
                reply.truncate(reply_start);
                crate::commands::native_error(reply, &e);
                Ok(false)
            }
            result => result,
        }
    }

    fn args(&self) -> Args<'_> {
        Args::from_spans(&self.data, &self.spans)
    }
}

pub(super) struct AtomicRows<'a> {
    members: Option<&'a dyn nazo_state::native::SetBackend>,
    original: Cow<'a, [Option<EntryRef<'a, [u8]>>]>,
    pub(super) changes: Vec<TransactionEdit>,
    // Allocated only for keys whose private image consists entirely of bounded
    // byte patches. Complete replacements discard their obsolete redo.
    patches: BTreeMap<usize, nazo_state::BytePatch>,
    at: Instant,
    pub(super) list_pushes: Vec<usize>,
    offset: usize,
    tracking_keys: Option<Vec<std::sync::Arc<[u8]>>>,
    // True is pending expiry; false records an actual business lookup which
    // reclaimed it. Empty on the ordinary path, including large live scopes.
    expired: BTreeMap<usize, bool>,
    replay: bool,
}

impl<'a> AtomicRows<'a> {
    fn select_database(
        &mut self,
        qualified: &[(u64, &[u8])],
        selected: u64,
    ) -> std::ops::Range<usize> {
        let range = db_range(qualified, selected);
        if let Some(set) = self.members {
            set.select_rows(range.clone());
        }
        self.offset = range.start;
        range
    }

    fn execute_transfer(
        &mut self,
        args: Args<'_>,
        current: u64,
        waiters: &crate::session::Waiters,
        qualified: &[(u64, &[u8])],
        reply: &mut Vec<u8>,
    ) -> io::Result<()> {
        match crate::transfer::Transfer::parse(
            args,
            current,
            waiters.databases,
            waiters.cluster_mode(),
        ) {
            Ok(op) => {
                let offset = std::mem::replace(&mut self.offset, 0);
                let result = op.apply_result(
                    self,
                    qualified.binary_search(&op.source).unwrap(),
                    qualified.binary_search(&op.destination).unwrap(),
                );
                self.offset = offset;
                result?.append(reply);
            }
            Err(e) => error(reply, e),
        }
        Ok(())
    }

    pub(super) fn new(original: &'a [Option<EntryRef<'a, [u8]>>], at: Instant) -> Self {
        Self {
            members: None,
            original: Cow::Borrowed(original),
            patches: BTreeMap::new(),
            at,
            list_pushes: Vec::new(),
            offset: 0,
            tracking_keys: None,
            expired: BTreeMap::new(),
            replay: crate::replay::replaying(),
            changes: (0..original.len()).map(|_| Change::Keep.into()).collect(),
        }
    }
    #[cfg(all(feature = "lua", feature = "replication"))]
    fn capture_script_images(
        &self,
        images: &mut crate::replication::effects::ScriptImages,
        physical: &[&[u8]],
        row_index: impl Fn(usize, &[u8]) -> Option<usize>,
    ) -> io::Result<()> {
        for (position, scope_key) in physical.iter().enumerate() {
            let Some(index) = row_index(position, scope_key) else {
                continue;
            };
            if !matches!(
                self.changes[index],
                TransactionEdit::Value(Change::Keep)
                    | TransactionEdit::Touch
                    | TransactionEdit::Representation { .. }
            ) {
                images.push(scope_key, self.entry(index))?;
            }
        }
        Ok(())
    }

    fn take_edit(&mut self, index: usize) -> TransactionEdit {
        let edit = std::mem::replace(&mut self.changes[index], Change::Keep.into());
        match (edit, self.patches.remove(&index)) {
            (
                TransactionEdit::Put {
                    value,
                    expires_at,
                    no_evict,
                    access,
                },
                Some(patch),
            ) if self.original[index]
                .is_some_and(|row| row.expires_at == expires_at && row.no_evict == no_evict) =>
            {
                debug_assert!(patch.validate(&value).is_ok());
                // The private image has served all in-scope reads. Publication
                // and WAL now use its exact prepared edits under the same guard.
                TransactionEdit::Patch { patch, access }
            }
            (edit, _) => edit,
        }
    }
    pub(super) fn finish_edits(&mut self) -> Vec<TransactionEdit> {
        (0..self.changes.len())
            .map(|index| self.take_edit(index))
            .collect()
    }
    fn with_expired(mut self, expired: u64) -> Self {
        let mut remaining = expired;
        while remaining != 0 {
            let index = remaining.trailing_zeros() as usize;
            self.expired.insert(index, true);
            remaining &= remaining - 1;
        }
        self
    }
    pub(super) fn with_observed_expiry(mut self, expired: &dyn Fn(usize) -> bool) -> Self {
        for index in 0..self.original.len() {
            if expired(index) {
                self.expired.insert(index, true);
            }
        }
        self
    }
    /// A command error rolls back its writes, while expiry already observed
    /// by the command still publishes. No values are copied for this rollback.
    pub(super) fn retain_expiry(&mut self) {
        for change in &mut self.changes {
            *change = Change::Keep.into();
        }
        self.patches.clear();
        self.list_pushes.clear();
        for (&index, &pending) in &self.expired {
            if !pending {
                self.changes[index] = Change::Delete.into();
            }
        }
    }
    pub(super) fn reclaimed_expiries(&self) -> Vec<usize> {
        self.expired
            .iter()
            .filter_map(|(&index, &pending)| (!pending).then_some(index))
            .collect()
    }
    fn with_tracking(mut self, keys: &[&[u8]]) -> Self {
        if crate::client::tracking::atomic_active() {
            self.tracking_keys = Some(keys.iter().map(|key| std::sync::Arc::from(*key)).collect());
        }
        self
    }
    fn tracked_change(&self, index: usize) -> crate::client::tracking::Change {
        self.tracking_keys
            .as_ref()
            .and_then(|keys| keys.get(self.offset + index))
            .map_or_else(Default::default, |key| {
                crate::client::tracking::prepare_change(key, false)
            })
    }
}

impl Rows for AtomicRows<'_> {
    fn set_access(&mut self, index: usize, state: nazo_state::AccessMetadata) -> io::Result<()> {
        match self.changes.get_mut(self.offset + index) {
            Some(TransactionEdit::Put { access, .. }) => {
                *access = state;
                Ok(())
            }
            _ => Err(io::Error::other("private access requires a staged value")),
        }
    }
    fn expired(&self, index: usize) -> bool {
        if self.replay {
            return false;
        }
        let absolute = self.offset + index;
        let due = self
            .original
            .get(absolute)
            .copied()
            .flatten()
            .is_some_and(|entry| entry.expires_at.is_some_and(|at| at <= self.at))
            && matches!(
                self.changes.get(absolute),
                Some(TransactionEdit::Value(Change::Keep) | TransactionEdit::Touch)
            );
        self.expired.get(&absolute) == Some(&true) || due
    }
    fn reclaim(&mut self, index: usize) -> io::Result<bool> {
        if self.expired(index) {
            let absolute = self.offset + index;
            let tracking = self.tracked_change(index);
            self.patches.remove(&absolute);
            self.changes[absolute] = Change::Delete.into();
            self.expired.insert(absolute, false);
            tracking.commit();
            return Ok(true);
        }
        Ok(false)
    }
    fn command_time(&self) -> Instant {
        self.at
    }
    fn entry(&self, index: usize) -> Option<EntryRef<'_, [u8]>> {
        let index = self.offset + index;
        let value = match self.changes.get(index)? {
            // Only take_edit produces final patches, after the last private read.
            TransactionEdit::ContainerDelta(_) | TransactionEdit::Patch { .. } => {
                unreachable!("unmaterialized transaction row")
            }
            TransactionEdit::Value(Change::Keep) | TransactionEdit::Touch => self.original[index]?,
            TransactionEdit::Expiration(at) => EntryRef {
                allocated_bytes: self.original[index]?.allocated_bytes,
                access: self.original[index].and_then(|entry| entry.access),
                access_word: self.original[index].map_or_else(
                    || nazo_state::AccessConfig::modified_word(0),
                    |row| nazo_state::AccessConfig::modified_word(row.access_word),
                ),
                no_evict: self.original[index]?.no_evict,
                value: self.original[index]?.value,
                expires_at: *at,
            },
            TransactionEdit::Value(Change::Put { value, expires_at })
            | TransactionEdit::Representation { value, expires_at } => EntryRef {
                allocated_bytes: value.capacity() + std::mem::size_of::<TransactionEdit>(),
                access: self.original[index].and_then(|entry| entry.access),
                access_word: self.original[index].map_or_else(
                    || nazo_state::AccessConfig::modified_word(0),
                    |row| nazo_state::AccessConfig::modified_word(row.access_word),
                ),
                no_evict: self.original[index].is_some_and(|entry| entry.no_evict),
                value: value.as_slice(),
                expires_at: *expires_at,
            },
            TransactionEdit::Metadata {
                expires_at,
                no_evict,
            } => EntryRef {
                allocated_bytes: self.original[index]?.allocated_bytes,
                access: self.original[index].and_then(|entry| entry.access),
                access_word: self.original[index].map_or_else(
                    || nazo_state::AccessConfig::modified_word(0),
                    |row| nazo_state::AccessConfig::modified_word(row.access_word),
                ),
                value: self.original[index]?.value,
                expires_at: *expires_at,
                no_evict: *no_evict,
            },
            TransactionEdit::Put {
                value,
                expires_at,
                no_evict,
                access,
            } => EntryRef {
                allocated_bytes: value.capacity()
                    + std::mem::size_of::<TransactionEdit>()
                    + access.allocated_bytes(),
                access: match access {
                    nazo_state::AccessMetadata::Preserve => {
                        self.original[index].and_then(|entry| entry.access)
                    }
                    _ => access.reference(),
                },
                access_word: access.word().unwrap_or_else(|| {
                    self.original[index].map_or_else(
                        || nazo_state::AccessConfig::modified_word(0),
                        |row| row.access_word,
                    )
                }),
                value: value.as_slice(),
                expires_at: *expires_at,
                no_evict: *no_evict,
            },
            TransactionEdit::Value(Change::Delete) => return None,
        };
        let expirable = !self.replay;
        if expirable && value.expires_at.is_some_and(|d| d <= self.at) {
            None
        } else {
            Some(value)
        }
    }

    fn set(&mut self, index: usize, change: Change<Vec<u8>>) -> io::Result<()> {
        if !matches!(change, Change::Keep)
            && (!matches!(change, Change::Delete) || self.entry(index).is_some())
        {
            let tracking = self.tracked_change(index);
            let was_missing = self.entry(index).is_none();
            let no_evict = self.entry(index).is_some_and(|row| row.no_evict);
            let access = if was_missing && matches!(change, Change::Put { .. }) {
                nazo_state::AccessMetadata::Word(nazo_state::AccessConfig::modified_word(0))
            } else if matches!(change, Change::Put { .. }) {
                match &mut self.changes[self.offset + index] {
                    TransactionEdit::Put { access, .. } => std::mem::take(access),
                    _ => Default::default(),
                }
            } else {
                Default::default()
            };
            self.patches.remove(&(self.offset + index));
            self.changes[self.offset + index] = match change {
                Change::Put { value, expires_at } => TransactionEdit::Put {
                    value,
                    expires_at,
                    no_evict,
                    access,
                },
                Change::Delete
                    if self
                        .members
                        .is_some_and(|s| s.clear_replacement(self.offset + index)) =>
                {
                    Change::Keep.into()
                }
                other => other.into(),
            };
            tracking.commit();
        }
        Ok(())
    }

    fn put_object(
        &mut self,
        index: usize,
        value: Vec<u8>,
        expires_at: Option<Instant>,
        no_evict: bool,
    ) -> io::Result<()> {
        self.set(index, Change::Put { value, expires_at })?;
        let TransactionEdit::Put { no_evict: flag, .. } = &mut self.changes[self.offset + index]
        else {
            unreachable!()
        };
        *flag = no_evict;
        Ok(())
    }
    fn metadata(
        &mut self,
        index: usize,
        expires_at: Option<Instant>,
        no_evict: bool,
    ) -> io::Result<()> {
        if self.entry(index).is_none() {
            return Err(io::Error::other("metadata requires a live value"));
        }
        let tracking = self.tracked_change(index);
        let current = &mut self.changes[self.offset + index];
        match current {
            TransactionEdit::Put {
                expires_at: at,
                no_evict: flag,
                ..
            } => {
                *at = expires_at;
                *flag = no_evict;
            }
            TransactionEdit::Value(Change::Put { value, .. })
            | TransactionEdit::Representation { value, .. } => {
                *current = TransactionEdit::Put {
                    value: std::mem::take(value),
                    expires_at,
                    no_evict,
                    access: Default::default(),
                };
            }
            _ => {
                *current = TransactionEdit::Metadata {
                    expires_at,
                    no_evict,
                }
            }
        }
        tracking.commit();
        Ok(())
    }
    fn byte_edit(&mut self, index: usize, edit: nazo_state::ByteEdit) -> io::Result<()> {
        let nazo_state::ByteEdit::Patch(patch) = edit else {
            return self.set(index, edit.into_change(self.entry(index))?);
        };
        let entry = self
            .entry(index)
            .ok_or_else(|| io::Error::other("byte patch requires a live value"))?;
        patch.validate(entry.value)?;
        if patch.is_empty() {
            return Ok(());
        }
        let no_evict = entry.no_evict;
        let budget = entry.value.len();
        let absolute = self.offset + index;
        // Do all potentially failing preparation before mutating the private
        // value. Accumulated redo is bounded by its full afterimage, and a
        // replacement/growth can never restart a delta against an older base.
        let start = matches!(
            self.changes[absolute],
            TransactionEdit::Value(Change::Keep)
                | TransactionEdit::Touch
                | TransactionEdit::Expiration(_)
                | TransactionEdit::Metadata { .. }
        );
        if let Some(prepared) = self.patches.get_mut(&absolute)
            && !prepared.append(&patch, budget)?
        {
            self.patches.remove(&absolute);
        }
        let start = start && patch.prepared_bytes() <= budget;
        let tracking = self.tracked_change(index);
        match &mut self.changes[absolute] {
            TransactionEdit::Value(Change::Put { value, .. })
            | TransactionEdit::Put { value, .. } => patch.apply(value)?,
            TransactionEdit::Representation { value, expires_at } => {
                patch.apply(value)?;
                self.changes[absolute] = TransactionEdit::Put {
                    value: std::mem::take(value),
                    expires_at: *expires_at,
                    no_evict,
                    access: Default::default(),
                };
            }
            _ => {
                let entry = self.entry(index).unwrap();
                let expires_at = entry.expires_at;
                let mut value = entry.value.to_vec();
                patch.apply(&mut value)?;
                self.changes[absolute] = TransactionEdit::Put {
                    value,
                    expires_at,
                    no_evict,
                    access: Default::default(),
                };
            }
        }
        if start {
            self.patches.insert(absolute, patch);
        }
        tracking.commit();
        Ok(())
    }
    fn touch(&mut self, index: usize) -> io::Result<()> {
        let tracking = self.tracked_change(index);
        let current = &mut self.changes[self.offset + index];
        if matches!(current, TransactionEdit::Value(Change::Keep)) {
            *current = TransactionEdit::Touch;
        } else if let TransactionEdit::Representation { value, expires_at } = current {
            let (value, expires_at) = (std::mem::take(value), *expires_at);
            *current = Change::Put { value, expires_at }.into();
        }
        tracking.commit();
        Ok(())
    }

    fn list_pushed(&mut self, index: usize) {
        self.list_pushes.push(self.offset + index);
    }

    fn representation(
        &mut self,
        index: usize,
        value: Vec<u8>,
        expires_at: Option<Instant>,
    ) -> io::Result<()> {
        if self
            .entry(index)
            .is_none_or(|entry| entry.expires_at != expires_at)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid representation update",
            ));
        }
        let no_evict = self.entry(index).is_some_and(|row| row.no_evict);
        self.patches.remove(&(self.offset + index));
        let current = &mut self.changes[self.offset + index];
        *current = if matches!(
            current,
            TransactionEdit::Value(Change::Keep) | TransactionEdit::Representation { .. }
        ) {
            TransactionEdit::Representation { value, expires_at }
        } else {
            TransactionEdit::Put {
                value,
                expires_at,
                no_evict,
                access: Default::default(),
            }
        };
        Ok(())
    }

    fn expire(&mut self, index: usize, at: Option<Instant>) -> io::Result<()> {
        if self.entry(index).is_none() {
            return Ok(());
        }
        let expirable = !self.replay;
        if expirable && at.is_some_and(|at| at <= self.at) {
            return self.set(index, Change::Delete);
        }
        let tracking = self.tracked_change(index);
        match &mut self.changes[self.offset + index] {
            TransactionEdit::Value(Change::Put { expires_at, .. })
            | TransactionEdit::Put { expires_at, .. }
            | TransactionEdit::Metadata { expires_at, .. } => *expires_at = at,
            TransactionEdit::Representation { value, .. } => {
                let value = std::mem::take(value);
                self.changes[self.offset + index] = Change::Put {
                    value,
                    expires_at: at,
                }
                .into();
            }
            edit => *edit = TransactionEdit::Expiration(at),
        }
        tracking.commit();
        Ok(())
    }
}

/// Run the script against the same declared-row staging used by EXEC. Script
/// errors are response bytes, not commit errors: successful writes survive.
#[cfg(feature = "lua")]
pub(super) fn script_rows(
    db: &impl Engine,
    database: u64,
    waiters: &crate::session::Waiters,
    keys: &[&[u8]],
    scope_required: bool,
    run: impl FnOnce(
        crate::engine::DynEngineRef<'_>,
        Option<&crate::scripting::ScriptQuery<'_>>,
    ) -> io::Result<Vec<u8>>,
) -> io::Result<Vec<u8>> {
    use crate::scripting::KeyRejection;

    let mut run = Some(run);
    let publications = crate::pubsub::Pending::script(waiters);
    let at = db.command_time();
    #[cfg(feature = "replication")]
    let mut images = (waiters.primary.active() && crate::replication::effects::collecting())
        .then(crate::replication::effects::ScriptImages::default);
    let result = DatabaseId(database).with_keys(keys, |physical| {
        let _tracking = crate::client::tracking::atomic();
        // Search commands can be computed at runtime. An empty catalog keeps
        // the fixed-key path; a live catalog needs the established scope.
        #[cfg(feature = "search")]
        let indexed = crate::search::script_catalog_present(db);
        #[cfg(not(feature = "search"))]
        let indexed = false;
        let fixed = (!indexed && !scope_required).then(|| {
            db.commit_lookup(physical, |original, expired| {
                // Recheck before executing the VM, never retry a script after effects.
                #[cfg(feature = "search")]
                if crate::search::script_catalog_present(db) {
                    return Err(io::Error::other(KeyRejection::Indexed));
                }
                if physical.iter().any(|key| db.search_matches(key)) {
                    return Err(io::Error::other(KeyRejection::Indexed));
                }
                let mut rows = AtomicRows::new(original, at)
                    .with_observed_expiry(expired)
                    .with_tracking(keys);
                let script_keys = crate::pipeline::ScriptKeys::Exact(keys);
                let staged = Staged::new(keys, &mut rows)
                    .with_transaction_config(db, waiters)
                    .with_publications(&publications)
                    .with_script_keys(Some(&script_keys))
                    .with_script_database(database);
                let reply = run.take().expect("script runs once")(
                    crate::engine::DynEngineRef(&staged),
                    None,
                )?;
                if crate::scripting::ldb::discard_writes() {
                    return Ok((
                        (0..original.len()).map(|_| Change::Keep.into()).collect(),
                        (reply, Vec::new(), false),
                    ));
                }
                #[cfg(feature = "replication")]
                if !publications.can_publish_script_scope() {
                    return Err(io::Error::other(KeyRejection::ReplicationBudget));
                }
                #[cfg(feature = "replication")]
                if let Some(images) = &mut images {
                    rows.capture_script_images(images, physical, |index, _| Some(index))?;
                }
                let wakes = rows
                    .list_pushes
                    .iter()
                    .map(|&index| physical[index].to_vec())
                    .collect();
                Ok((rows.finish_edits(), (reply, wakes, true)))
            })
        });
        if run.is_some()
            && fixed.as_ref().is_none_or(|attempt| {
                attempt.as_ref().is_err_and(|error| {
                    matches!(
                        error
                            .get_ref()
                            .and_then(|cause| cause.downcast_ref::<KeyRejection>()),
                        Some(KeyRejection::Indexed)
                    )
                })
            })
        {
            return scope::run_scoped_script(
                db,
                database,
                waiters,
                (keys, physical),
                &publications,
                run.take().expect("script has not run"),
                #[cfg(feature = "replication")]
                images.as_mut(),
            );
        }
        fixed.expect("indexed scope returned before the fixed-row result")
    });
    // Reject inside the commit callback to abort the staged operation. Only
    // explicit script admission and replication budget errors become ordinary
    // replies after leaving storage.
    match result {
        Ok((reply, mut pushes, published)) => {
            #[cfg(feature = "replication")]
            if published && let Some(images) = images {
                images.committed();
            }
            if published {
                publications.commit()?;
            }
            pushes.sort_unstable();
            pushes.dedup();
            for physical in pushes {
                let (database, key) = crate::database::unpack(&physical)?;
                waiters.lists.pushed(DatabaseId(database), key);
            }
            Ok(reply)
        }
        Err(error) => {
            let Some(rejection) = error
                .get_ref()
                .and_then(|error| error.downcast_ref::<KeyRejection>())
            else {
                return Err(error);
            };
            let mut reply = Vec::new();
            rejection.reply(&mut reply);
            Ok(reply)
        }
    }
}

#[cfg(all(test, feature = "lua"))]
#[path = "../tests/unit/transaction/script_admission.rs"]
mod script_admission_tests;
