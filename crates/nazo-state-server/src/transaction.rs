//! Connection-local MULTI queue over a single atomic store write set.
use crate::{
    blocking_list::Operation,
    commands::{key_range, metadata::Metadata},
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

#[cfg(feature = "lua")]
mod queued;
mod scope;
#[cfg(feature = "lua")]
mod script_rows;
#[cfg(feature = "lua")]
pub(crate) use script_rows::{script_requires_scope, script_rows, script_scope_supports};
#[cfg(all(test, any(feature = "replication", feature = "lua")))]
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
    sets_memory_limit: bool,
    #[cfg(feature = "lua")]
    extensions: queued::Plan,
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
    delayed: Vec<(usize, Args<'a>, bool, RespVersion)>,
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
        #[cfg(feature = "lua")] control: impl Fn(&Command, u64, &mut Vec<u8>) -> io::Result<bool>,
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
                    .push((self.reply.len(), args, self.replies.enabled(), ver));
                continue;
            }
            if args.at(0).eq_ignore_ascii_case(b"CONFIG")
                && waiters
                    .config
                    .apply(db, waiters, args, ver, &mut self.reply)?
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
            if control(command, current, &mut self.reply)? {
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
    args: crate::resp::OwnedArgs,
    keys: Keys,
}

enum Keys {
    Scope,
    #[cfg(feature = "lua")]
    Extension(queued::Operation),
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
    Range([i8; 3]),
    CountedPairs,
    SetMove,
    Members(usize),
    Fields(usize),
    PagedSequence,
    Scores(usize),
    #[cfg(feature = "vector")]
    Vectors(usize),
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
    Geo,
    #[cfg(feature = "timeseries")]
    Numbered,
    SketchMerge,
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

fn plan(a: Args<'_>, metadata: Option<&Metadata>) -> Result<Keys, &'static str> {
    // Queue-time checks only choose the locked keys and enforce arity.
    // Options, value types and execution semantics stay in the ordinary
    // command evaluator and can fail independently in the EXEC reply.
    let mut word = [0; 32];
    let name =
        crate::engine::command_word(a.at(0), &mut word).ok_or("command not supported in MULTI")?;
    plan_word(a, name, &mut false, metadata)
}

fn plan_word(
    a: Args<'_>,
    name: &[u8],
    nestable: &mut bool,
    metadata: Option<&Metadata>,
) -> Result<Keys, &'static str> {
    let n = a.len();
    let arity = metadata.is_some_and(|row| row.accepts_execution_arity(n));
    if matches!(
        name,
        b"OBJECT" | b"MEMORY" | b"SLOWLOG" | b"LATENCY" | b"HOTKEYS"
    ) {
        if !arity || metadata.is_none_or(|row| row.family) {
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
        let sub = metadata.map(|row| row.lookup);
        *nestable = matches!(
            sub,
            Some("bless|get" | "bless|set" | "bless|clear" | "bless|scan")
        );
        return if !arity {
            Err("wrong number of arguments")
        } else if sub == Some("bless|scan") {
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
        return arity
            .then_some(Keys::Scope)
            .ok_or("wrong number of arguments");
    }
    #[cfg(feature = "lua")]
    if let Some(op) = queued::Operation::parse(name, a) {
        return op
            .arity_error(a)
            .is_none()
            .then_some(Keys::Extension(op))
            .ok_or("wrong number of arguments");
    }
    let one = Keys::One(1);
    // These commands have static first/last/step positions. Keep the
    // compiled positions with the plan rather than parsing key specs in EXEC.
    let range = || Keys::Range(metadata.expect("known range command").details().positions);
    // Mark commands that can run inside the current native transaction.
    // Session controls and commands requiring a fresh transaction stay out.
    let mut nested = |args| {
        *nestable = true;
        args
    };
    let (keys, valid) = match name {
        b"PUBLISH" | b"SPUBLISH" => nested((Keys::Scope, arity)),
        b"SUBSCRIBE" | b"PSUBSCRIBE" | b"SSUBSCRIBE" | b"PUBSUB" => (Keys::Scope, n >= 2),
        b"UNSUBSCRIBE" | b"PUNSUBSCRIBE" | b"SUNSUBSCRIBE" => (Keys::Scope, true),
        #[cfg(feature = "search")]
        b"FT.SUGADD" => nested((one, (4..=7).contains(&n))),
        #[cfg(feature = "search")]
        b"FT.SUGGET" => nested((one, (3..=10).contains(&n))),
        #[cfg(feature = "search")]
        b"FT.SUGDEL" | b"FT.SUGLEN" => nested((one, arity)),
        b"FLUSHDB" | b"FLUSHALL" => (Keys::Scope, true),
        b"SWAPDB" => (Keys::Scope, arity),
        b"SORT" | b"SORT_RO" => nested((Keys::Scope, arity)),
        b"INCRBYFLOAT" | b"INCREX" => nested((one, arity)),
        b"LCS" => nested((range(), arity)),
        b"ARGET" | b"ARSEEK" | b"ARLEN" | b"ARCOUNT" | b"ARNEXT" | b"ARGETRANGE" | b"ARMGET"
        | b"ARDEL" | b"ARINSERT" | b"ARLASTITEMS" | b"ARSET" | b"ARMSET" | b"ARDELRANGE"
        | b"ARRING" | b"ARSCAN" | b"AROP" | b"ARGREP" | b"ARINFO" => nested((one, arity)),
        b"SPOP" => nested((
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
        b"SRANDMEMBER" => nested((one, n == 2 || n == 3)),
        b"HRANDFIELD" => nested((Keys::PurgeFields, (2..=4).contains(&n))),
        b"ZRANDMEMBER" => nested((one, (2..=4).contains(&n))),
        b"HSCAN" => nested((Keys::Fields(0), arity)),
        b"SSCAN" | b"ZSCAN" => nested((one, arity)),
        b"BITOP" => nested((Keys::Bitmap, arity)),
        b"BITROAROP" if crate::replay::replaying() => (Keys::Bitmap, n >= 4),
        b"BITCONVERT" if crate::replay::replaying() => (one, n == 2),
        b"BITFIELD" | b"BITFIELD_RO" => nested((one, arity)),
        b"BITCOUNT" => nested((one, matches!(n, 2 | 4 | 5))),
        b"BITRANGEINTARRAY" => nested((one, arity)),
        b"BITPOS" => nested((one, (3..=6).contains(&n))),
        b"GEOADD" | b"GEOPOS" | b"GEOHASH" => nested((one, arity)),
        b"GEODIST" => nested((one, n == 4 || n == 5)),
        b"GEOSEARCH" => nested((one, arity)),
        b"GEOSEARCHSTORE" => nested((range(), arity)),
        b"GEORADIUS" | b"GEORADIUS_RO" | b"GEORADIUSBYMEMBER" | b"GEORADIUSBYMEMBER_RO" => {
            nested((Keys::Geo, arity))
        }
        b"PFADD" => nested((one, arity)),
        b"PFDEBUG" => (Keys::One(2), arity),
        b"MIGRATE" => (Keys::Scope, arity),
        b"TRIMSLOTS" => (Keys::Scope, arity),
        b"PFCOUNT" | b"PFMERGE" => nested((Keys::All, arity)),
        b"ZINCRBY" => nested((Keys::Scores(1), arity)),
        b"ZCARD" | b"ZSCORE" => nested((Keys::Scores(0), arity)),
        b"ZREM" => nested((Keys::Scores(n.saturating_sub(2)), arity)),
        b"ZCOUNT" | b"ZLEXCOUNT" | b"ZREMRANGEBYSCORE" | b"ZREMRANGEBYLEX" | b"ZREMRANGEBYRANK" => {
            nested((one, arity))
        }
        b"ZMSCORE" => nested((Keys::Scores(0), arity)),
        b"ZRANK" | b"ZREVRANK" => nested((Keys::Scores(0), n == 3 || n == 4)),
        b"ZPOPMIN" | b"ZPOPMAX" => nested((
            Keys::Scores(if n == 2 {
                1
            } else {
                a.get(2)
                    .and_then(|v| std::str::from_utf8(v).ok()?.parse().ok())
                    .unwrap_or(usize::MAX)
            }),
            n == 2 || n == 3,
        )),
        b"ZRANGE" | b"ZREVRANGE" | b"ZRANGEBYSCORE" | b"ZREVRANGEBYSCORE" | b"ZRANGEBYLEX"
        | b"ZREVRANGEBYLEX" => nested((Keys::Scores(0), arity)),
        b"SMOVE" => nested((Keys::SetMove, arity)),
        b"ZRANGESTORE" | b"ZMOVE" | b"ZMOVEMEMBER" => nested((range(), arity)),
        b"ZMPOP" => nested((Keys::Counted, arity)),
        b"SMISMEMBER" => nested((Keys::Members(0), arity)),
        b"SINTER" => nested((Keys::Intersection, arity)),
        b"SUNION" | b"SDIFF" | b"SINTERSTORE" | b"SUNIONSTORE" | b"SDIFFSTORE" => {
            nested((Keys::All, arity))
        }
        b"SINTERCARD" | b"SUNIONCARD" | b"SDIFFCARD" | b"ZUNION" | b"ZINTER" | b"ZDIFF"
        | b"ZINTERCARD" => nested((Keys::Counted, arity)),
        b"ZUNIONSTORE" | b"ZINTERSTORE" | b"ZDIFFSTORE" => nested((Keys::SketchMerge, arity)),
        b"HIMPORT" => (Keys::HashImport, n >= 2),
        b"HSTRLEN" | b"HGET" | b"HEXISTS" => nested((Keys::Fields(1), arity)),
        b"HLEN" | b"HGETALL" | b"HKEYS" | b"HVALS" => nested((Keys::Fields(0), arity)),
        b"HMGET" | b"HDEL" => nested((Keys::Fields(n.saturating_sub(2)), arity)),
        b"HSETNX" | b"HINCRBY" | b"HINCRBYFLOAT" => nested((Keys::Fields(1), arity)),
        b"HEXPIRE" | b"HPEXPIRE" | b"HEXPIREAT" | b"HPEXPIREAT" | b"HSETEX" => {
            nested((Keys::Fields(n), arity))
        }
        b"SEXPIRE" | b"SPEXPIRE" | b"SEXPIREAT" | b"SPEXPIREAT" | b"STTL" | b"SPTTL"
        | b"SEXPIRETIME" | b"SPEXPIRETIME" | b"SPERSIST" | b"SADDEX" => {
            nested((Keys::Members(n), arity))
        }
        b"HTTL" | b"HPTTL" | b"HEXPIRETIME" | b"HPEXPIRETIME" | b"HPERSIST" | b"HGETEX"
        | b"HGETDEL" => nested((Keys::Fields(n), arity)),
        b"LSET" | b"LRANGE" | b"LINDEX" => nested((Keys::PagedSequence, arity)),
        b"LTRIM" | b"LREM" | b"LPOS" => nested((one, arity)),
        b"LINSERT" => nested((Keys::PagedSequence, arity)),
        b"LPOP" | b"RPOP" => nested((
            if n == 2 { Keys::PagedSequence } else { one },
            n == 2 || n == 3,
        )),
        b"DELEX" | b"DIGEST" => nested((one, arity)),
        #[cfg(feature = "replication")]
        b"REPLICAOF" | b"SLAVEOF" => (Keys::Replica, arity),
        b"CONFIG" => (Keys::None, n >= 2),
        b"CLIENT" | b"ACL" => (Keys::Scope, n >= 2),
        #[cfg(feature = "cluster")]
        b"CLUSTER" => (Keys::Scope, n >= 2),
        b"AUTH" => (Keys::Scope, n == 2 || n == 3),
        b"HELLO" => (Keys::Scope, arity),
        #[cfg(feature = "replication")]
        b"REPLCONF" => (Keys::Scope, arity),
        #[cfg(feature = "cluster")]
        b"ASKING" | b"READONLY" | b"READWRITE" => (Keys::Scope, arity),
        b"ECHO" => (Keys::Stateless, arity),
        b"MONITOR" => (Keys::None, arity),
        b"LOLWUT" => (Keys::None, arity),
        b"COMMAND" => (Keys::None, n >= 1),
        b"INFO" => (Keys::Scope, arity),
        #[cfg(feature = "replication")]
        b"FAILOVER" => (Keys::Scope, arity),
        #[cfg(all(feature = "search", feature = "cluster"))]
        b"SEARCH.CLUSTERINFO" | b"SEARCH.CLUSTERREFRESH" => (Keys::Scope, arity),
        #[cfg(feature = "timeseries")]
        b"TIMESERIES.CLUSTERSET" | b"TIMESERIES.REFRESHCLUSTER" => (Keys::Scope, arity),
        b"PFSELFTEST" => (Keys::None, arity),
        b"ROLE" => (Keys::Scope, arity),
        b"DBSIZE" | b"RANDOMKEY" | b"KEYS" | b"SCAN" => nested((Keys::Scope, arity)),
        b"BGSAVE" | b"BGREWRITEAOF" | b"LASTSAVE" | b"BACKUP" | b"MODULE" => (Keys::Scope, true),
        b"UNWATCH" => (Keys::None, arity),
        b"RENAME" | b"RENAMENX" | b"MOVE" | b"COPY" => nested((Keys::Transfer, arity)),
        b"SELECT" => (Keys::Select, arity),
        #[cfg(feature = "json")]
        b"JSON.MSET" => nested((range(), arity)),
        #[cfg(feature = "json")]
        b"JSON.DEBUG" => nested((if n >= 3 { Keys::One(2) } else { Keys::None }, arity)),
        #[cfg(feature = "json")]
        b"JSON.MGET" => nested((range(), arity)),
        #[cfg(feature = "json")]
        b"JSON.MERGE" | b"JSON.SET" | b"JSON.OBJKEYS" | b"JSON.RESP" | b"JSON.ARRINDEX"
        | b"JSON.CLEAR" | b"JSON.ARRPOP" | b"JSON.TOGGLE" | b"JSON.STRAPPEND" => {
            nested((one, arity))
        }
        #[cfg(feature = "json")]
        b"JSON.ARRAPPEND" => nested((one, arity)),
        #[cfg(feature = "json")]
        b"JSON.ARRTRIM" | b"JSON.ARRINSERT" | b"JSON.NUMINCRBY" | b"JSON.NUMMULTBY"
        | b"JSON.NUMPOWBY" | b"JSON.GET" | b"JSON.TYPE" | b"JSON.ARRLEN" | b"JSON.STRLEN"
        | b"JSON.OBJLEN" | b"JSON.DEL" | b"JSON.FORGET" => nested((one, arity)),
        b"WAIT" => (Keys::None, arity),
        b"WAITAOF" => (Keys::None, arity),
        b"TIME" => (Keys::Stateless, arity),
        b"PING" => (Keys::Stateless, true),
        b"DEL" | b"UNLINK" => (Keys::Remove, arity),
        b"EXISTS" | b"MGET" => (Keys::Metadata, arity),
        b"TOUCH" => nested((Keys::All, arity)),
        word if crate::session::route::blocking_list_word(word) => {
            nested((Keys::BlockingList, arity))
        }
        b"MSETEX" => nested((Keys::CountedPairs, arity)),
        b"MSET" | b"MSETNX" => (range(), arity && !n.is_multiple_of(2)),
        b"TTL" | b"PTTL" | b"TYPE" => (Keys::Metadata, arity),
        b"SCARD" | b"SMEMBERS" | b"SISMEMBER" => nested((Keys::Members(0), arity)),
        b"GET" | b"STRLEN" => (Keys::ReadBytes, arity),
        b"GETRANGE" | b"SUBSTR" => (Keys::ReadBytes, arity),
        b"GETBIT" => (Keys::ReadBytes, arity),
        b"INCR" | b"DECR" | b"GETDEL" => nested((one, arity)),
        b"LLEN" | b"XLEN" => nested((Keys::PagedSequence, arity)),
        #[cfg(feature = "vector")]
        b"VCARD" | b"VDIM" => nested((Keys::Vectors(0), arity)),
        b"INCRBY" | b"DECRBY" | b"GETSET" | b"SETNX" | b"APPEND" => nested((one, arity)),
        #[cfg(feature = "vector")]
        b"VREM" => nested((Keys::Vectors(1), arity)),
        b"SETEX" | b"PSETEX" | b"SETRANGE" | b"SETBIT" => nested((one, arity)),
        b"SET" => (
            Keys::Store {
                only_if_absent: n == 4 && a.at(3).eq_ignore_ascii_case(b"NX"),
            },
            arity,
        ),
        b"SADD" | b"SREM" => nested((Keys::Members(n.saturating_sub(2)), arity)),
        b"LPUSH" | b"RPUSH" | b"LPUSHX" | b"RPUSHX" | b"XDEL" => {
            nested((Keys::PagedSequence, arity))
        }
        b"HSET" | b"HMSET" => nested((
            Keys::Fields((n / 2).saturating_sub(1)),
            n >= 4 && n.is_multiple_of(2),
        )),
        b"ZADD" => nested((Keys::Scores(n / 2), arity)),
        b"XRANGE" | b"XREVRANGE" => nested((Keys::PagedSequence, arity)),

        b"PERSIST" => (Keys::Deadline, arity),
        b"DUMP" => nested((one, arity)),
        b"EXPIRETIME" | b"PEXPIRETIME" => nested((Keys::Metadata, arity)),
        b"GETEX" | b"RESTORE" => nested((one, arity)),
        b"RESTORE-ASKING" => (one, arity),
        b"EXPIRE" | b"PEXPIRE"
            if n >= 3
                && std::str::from_utf8(a.at(2))
                    .ok()
                    .and_then(|s| s.parse::<i64>().ok())
                    .is_some_and(|v| v > 0) =>
        {
            nested((Keys::Deadline, true))
        }
        b"EXPIRE" | b"PEXPIRE" | b"EXPIREAT" | b"PEXPIREAT" => nested((one, arity)),
        #[cfg(feature = "vector")]
        b"VADD" => nested((Keys::Vectors(1), arity)),
        #[cfg(feature = "vector")]
        b"VSIM" | b"VINFO" | b"VISMEMBER" | b"VGETATTR" => nested((Keys::Vectors(0), arity)),
        #[cfg(feature = "vector")]
        b"VSETATTR" => nested((Keys::Vectors(1), arity)),
        #[cfg(feature = "vector")]
        b"VEMB" => nested((Keys::Vectors(0), arity)),
        #[cfg(feature = "vector")]
        b"VLINKS" => nested((Keys::Vectors(0), n == 3 || n == 4)),
        #[cfg(feature = "vector")]
        b"VRANDMEMBER" => nested((Keys::Vectors(0), n == 2 || n == 3)),
        #[cfg(feature = "vector")]
        b"VRANGE" => nested((Keys::Vectors(0), arity)),
        b"XADD" => nested((
            if n >= 5 && (a.at(2) == b"*" || a.at(2).first().is_some_and(u8::is_ascii_digit)) {
                Keys::PagedSequence
            } else {
                one
            },
            arity,
        )),
        b"XREAD" | b"XREADGROUP" => nested((Keys::Streams, arity)),
        b"XTRIM" => nested((
            if !(2..n).any(|i| {
                a.at(i).eq_ignore_ascii_case(b"ACKED") || a.at(i).eq_ignore_ascii_case(b"DELREF")
            }) {
                Keys::PagedSequence
            } else {
                one
            },
            arity,
        )),
        #[cfg(feature = "probabilistic")]
        b"BF.RESERVE" | b"BF.EXISTS" | b"CF.EXISTS" | b"CF.COUNT" | b"BF.ADD" | b"CF.ADD"
        | b"CF.ADDNX" | b"CF.DEL" | b"BF.SCANDUMP" | b"CF.SCANDUMP" | b"BF.MEXISTS"
        | b"CF.MEXISTS" | b"CMS.QUERY" | b"TOPK.QUERY" | b"TOPK.COUNT" | b"BF.MADD"
        | b"TOPK.ADD" | b"BF.INSERT" | b"CF.INSERT" | b"CF.INSERTNX" => nested((one, arity)),
        #[cfg(feature = "probabilistic")]
        b"BF.INFO" => nested((one, n == 2 || n == 3)),
        #[cfg(feature = "probabilistic")]
        b"BF.CARD" | b"BF.DEBUG" | b"CF.DEBUG" | b"CF.INFO" | b"CF.COMPACT" | b"CMS.INFO"
        | b"TOPK.INFO" | b"BF.LOADCHUNK" | b"CF.LOADCHUNK" | b"CF.RESERVE" | b"TOPK.RESERVE" => {
            nested((one, arity))
        }
        #[cfg(feature = "probabilistic")]
        b"CMS.INITBYDIM" | b"CMS.INITBYPROB" => nested((one, n == 4 || n == 6)),
        #[cfg(feature = "probabilistic")]
        b"CMS.INCRBY" => nested((one, arity && n.is_multiple_of(2))),
        #[cfg(feature = "probabilistic")]
        b"TOPK.INCRBY" => nested((one, arity && n.is_multiple_of(2))),
        #[cfg(feature = "probabilistic")]
        b"TOPK._ADD_SEEDED" if crate::replay::replaying() => (one, n >= 4),
        #[cfg(feature = "probabilistic")]
        b"TOPK._INCRBY_SEEDED" if crate::replay::replaying() => {
            (one, n >= 5 && !n.is_multiple_of(2))
        }
        #[cfg(feature = "probabilistic")]
        b"CMS.MERGE" | b"TDIGEST.MERGE" => nested((Keys::SketchMerge, arity)),
        #[cfg(feature = "probabilistic")]
        b"TOPK.LIST" => nested((one, n == 2 || n == 3)),
        #[cfg(feature = "probabilistic")]
        b"TDIGEST.CREATE" => nested((one, n == 2 || n == 4)),
        #[cfg(feature = "probabilistic")]
        b"TDIGEST.INFO"
        | b"TDIGEST.MIN"
        | b"TDIGEST.MAX"
        | b"TDIGEST.RESET"
        | b"TDIGEST.ADD"
        | b"TDIGEST.QUANTILE"
        | b"TDIGEST.CDF"
        | b"TDIGEST.RANK"
        | b"TDIGEST.REVRANK"
        | b"TDIGEST.BYRANK"
        | b"TDIGEST.BYREVRANK"
        | b"TDIGEST.TRIMMED_MEAN" => nested((one, arity)),
        #[cfg(feature = "timeseries")]
        b"TS.READ" => nested((one, arity)),
        #[cfg(feature = "timeseries")]
        b"TS.QUERYINDEX" | b"TS.QUERYLABELS" | b"TS.MGET" | b"TS.MRANGE" | b"TS.MREVRANGE" => {
            nested((Keys::Scope, arity))
        }
        #[cfg(feature = "timeseries")]
        b"TS.NRANGE" | b"TS.NREVRANGE" => nested((Keys::Numbered, arity)),
        #[cfg(feature = "timeseries")]
        b"TS.CREATERULE" => nested((range(), arity)),
        #[cfg(feature = "timeseries")]
        b"TS.DELETERULE" => nested((range(), arity)),
        #[cfg(feature = "timeseries")]
        b"TS.MADD" => nested((range(), arity)),
        #[cfg(feature = "timeseries")]
        b"TS.GET" if n == 2 || n == 3 && a.at(2).eq_ignore_ascii_case(b"LATEST") => {
            nested((one, true))
        }
        #[cfg(feature = "timeseries")]
        b"TS.CREATE" | b"TS.ALTER" => nested((one, arity)),
        #[cfg(feature = "timeseries")]
        b"TS.GET" => (one, arity),
        #[cfg(feature = "timeseries")]
        b"TS.INFO" | b"TS.INCRBY" | b"TS.DECRBY" | b"TS.ADD" | b"TS.DEL" | b"TS.RANGE"
        | b"TS.REVRANGE" => nested((one, arity)),
        b"XSETID" => nested((one, arity)),
        b"XCFGSET" => nested((one, arity)),
        b"XIDMPRECORD" => nested((one, arity)),
        b"XACK" => nested((one, arity)),
        b"XNACK" => nested((one, arity)),
        b"XACKDEL" => nested((one, arity)),
        b"XDELEX" => nested((one, arity)),
        b"XPENDING" => nested((one, n == 3 || (6..=9).contains(&n))),
        b"XCLAIM" | b"XAUTOCLAIM" => nested((one, arity)),
        b"XINFO" | b"XGROUP" => match metadata.map(|row| row.lookup) {
            Some("xinfo|help" | "xgroup|help") => (Keys::None, arity),
            Some("xinfo") if n >= 2 => return Err("stream info subcommand not supported in MULTI"),
            Some("xgroup") if n >= 2 => {
                return Err("stream group subcommand not supported in MULTI");
            }
            _ => nested((Keys::One(2), arity)),
        },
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
        self.extensions.routed = admitted;
    }

    /// This transaction contains an invocation that may occupy its caller.
    #[cfg(feature = "lua")]
    pub(super) fn requires_deferred_execution(&self) -> bool {
        self.extensions.apply || self.extensions.strict
    }

    #[cfg(feature = "lua")]
    pub(super) fn requires_strict_commit(&self) -> bool {
        self.extensions.strict
    }

    fn apply_deferred(
        &self,
        db: &impl Engine,
        waiters: &crate::session::Waiters,
        delayed: Vec<(usize, Args<'_>, bool, RespVersion)>,
        reply: &mut Vec<u8>,
    ) -> io::Result<()> {
        let mut controls = Vec::with_capacity(delayed.len());
        let deferred_jobs = crate::persistence::Batch::enter();
        for (at, args, emit, ver) in delayed {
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
                    .command(db, args, ver, &mut control_reply)?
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
            #[cfg(feature = "vector")]
            if matches!(cmd.keys, Keys::Vectors(_)) {
                return true;
            }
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
                Keys::Extension(op) => {
                    qualified.extend(op.keys(args).tail(0).map(|key| (selected, key)));
                }
                Keys::None | Keys::Stateless | Keys::HashImport | Keys::Scope => {}
                #[cfg(feature = "replication")]
                Keys::Replica => {}
                Keys::SketchMerge => {
                    qualified.push((selected, args.at(1)));
                    if let Ok(n) = crate::commands::integer::<usize>(args.at(2))
                        && n <= args.len().saturating_sub(3)
                    {
                        qualified.extend(key_range(args, 3, n, 1).map(|k| (selected, k)));
                    }
                }
                #[cfg(feature = "timeseries")]
                Keys::Numbered => {
                    if let Ok(n) = crate::commands::integer::<usize>(args.at(1))
                        && n <= args.len().saturating_sub(4)
                    {
                        qualified.extend(key_range(args, 2, n, 1).map(|k| (selected, k)));
                    }
                }
                Keys::Range([first, last, step]) => {
                    let first = first as usize;
                    let end = if last < 0 {
                        args.len().saturating_add_signed(isize::from(last) + 1)
                    } else {
                        last as usize + 1
                    };
                    let count = end.saturating_sub(first).div_ceil(step as usize);
                    qualified.extend(
                        key_range(args, first, count, step as usize).map(|key| (selected, key)),
                    );
                }
                Keys::SetMove => {
                    qualified.extend(key_range(args, 1, 2, 1).map(|key| (selected, key)))
                }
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
                #[cfg(feature = "vector")]
                Keys::Vectors(_) => qualified.push((selected, args.at(1))),
                Keys::One(index) => qualified.push((selected, args.at(index))),
                Keys::Metadata | Keys::Remove | Keys::Intersection | Keys::All => {
                    qualified.extend(args.tail(1).map(|key| (selected, key)))
                }
                Keys::Bitmap => qualified.extend(args.tail(2).map(|key| (selected, key))),
                Keys::Counted => {
                    if let Ok(n) = crate::commands::integer::<usize>(args.at(1)) {
                        qualified.extend(key_range(args, 2, n, 1).map(|k| (selected, k)));
                    }
                }
                Keys::CountedPairs => {
                    if let Ok(n) = crate::engine::multi_set::count(args) {
                        qualified.extend(key_range(args, 2, n, 2).map(|key| (selected, key)));
                    }
                }
                Keys::Streams => {
                    let req = if args.at(0).eq_ignore_ascii_case(b"XREAD") {
                        crate::commands::stream_request::<false>(args)
                    } else {
                        crate::commands::stream_request::<true>(args)
                    };
                    if let Ok(req) = req {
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
            if matches!(command.keys, Keys::Extension(_))
                && crate::scripting::command_denies_oom(db, waiters, command.args())?
            {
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
        let row = metadata.map(|(_, row)| row);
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
            && !crate::diagnostics::admit_known(args, out, row)
        {
            self.poisoned = true;
            return;
        }
        if args.at(0).eq_ignore_ascii_case(b"COMMAND") && args.len() > 1 {
            if metadata
                .as_ref()
                .is_none_or(|(name, _)| !name.contains('|'))
            {
                self.poisoned = true;
                resp::unknown_command(out, args);
                return;
            }
            let (name, row) = metadata.unwrap();
            if !row.accepts_arity(args.len()) {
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
        let Ok(keys) = plan(args, row).inspect_err(|reason| {
            self.poisoned = true;
            if *reason == "wrong number of arguments" {
                #[cfg(feature = "lua")]
                let mut word = [0; 32];
                #[cfg(feature = "lua")]
                if let Some(name) = crate::engine::command_word(args.at(0), &mut word)
                    .and_then(|word| queued::Operation::parse(word, args))
                    .and_then(|op| op.arity_error(args))
                {
                    resp::wrong_arity(out, name);
                    return;
                }
                if let Some(row) = row
                    && row.lookup.starts_with('x')
                {
                    resp::wrong_arity(out, row.lookup.as_bytes());
                } else if crate::search::is_command(args.at(0)) {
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
        let len = args.payload_bytes();
        // Account for all copied bytes and argument metadata, including empties.
        let footprint = len + args.len() * size_of::<(usize, usize)>() + size_of::<Command>();
        if self.bytes.saturating_add(footprint) > QUEUE_BYTES {
            self.poisoned = true;
            error(out, "-ERR transaction queue limit exceeded");
            return;
        }
        let command = Command {
            args: crate::resp::OwnedArgs::capture(args, len),
            keys,
        };
        self.bytes += footprint;
        #[cfg(feature = "lua")]
        if let Keys::Extension(op) = command.keys {
            self.extensions.include(op);
        }
        if matches!(command.keys, Keys::None) && crate::config::sets_memory_limit(args) {
            self.sets_memory_limit = true;
        }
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
        let _limit = self
            .sets_memory_limit
            .then(|| waiters.memory.prepare_limit(db));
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
        // Dynamic commands must enter the existing native scope before
        // execution; never replay a script after observing or changing data.
        #[cfg(feature = "lua")]
        let dynamic_scope = self.extensions.dynamic;
        #[cfg(not(feature = "lua"))]
        let dynamic_scope = false;
        let whole_scope = replication_scope
            || dynamic_scope
            || self.commands.iter().any(|command| {
                matches!(command.keys, Keys::HashImport | Keys::Scope)
                    || crate::persistence::deferred(command.args())
            });

        #[cfg(feature = "lua")]
        let mut owner = None;
        #[cfg(feature = "lua")]
        let mut batch = queued::Batch::prepare(&self, db, waiters, whole_scope, &mut owner)?;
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
                batch,
                out,
            );
        }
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
                if query_scope || physical.iter().any(|key| db.search_matches(key)) {
                    needs_scope = true;
                    return Ok((false, Vec::new()));
                }
                let _tracking = crate::client::tracking::atomic();
                let mut run = |original: &[Option<EntryRef<'_, [u8]>>],
                               expired: u64,
                               set: Option<&dyn nazo_state::native::SetBackend>|
                 -> io::Result<_> {
                    if physical.iter().any(|key| db.search_matches(key)) {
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
                        |command, current, out| batch.control(command, current, waiters, ver, out),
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
                if let Some((roles, bound)) = member_plan(&declarations, &qualified, true) {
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
                    batch,
                    out,
                );
            }
            #[cfg(feature = "timeseries")]
            if let Some(key) = missing {
                discovered.push(key);
                continue;
            }
            #[cfg(feature = "lua")]
            {
                if committed {
                    batch.publish()?;
                }
                drop(batch);
            }
            if committed {
                waiters.clients.publish_pause(db, attempt.pause);
                self.apply_deferred(db, waiters, attempt.delayed, &mut attempt.reply)?;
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
                out.extend_from_slice(resp::nil_array(ver));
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
        #[cfg(feature = "vector")]
        if let Keys::Vectors(n) = kind {
            bound = bound.checked_add(*n)?;
            *role = if matches!(*role, Value | Vectors) {
                Vectors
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
        #[cfg(feature = "vector")]
        if *role == Vectors {
            if !(matches!(kind, Keys::Remove) || can_renew && matches!(kind, Keys::Deadline)) {
                *role = Bytes;
            }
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
        #[cfg(feature = "vector")]
        if matches!(kind, Keys::Store { .. }) {
            // These can precede the first vector command. A byte replacement
            // must not leave an independently staged vector on the same key.
            let role = &mut roles[keys.binary_search(key).ok()?];
            if *role == Vectors {
                *role = Bytes;
            }
        }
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
        self.args.as_args()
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
    fn capture_script_images<'k>(
        &self,
        images: &mut crate::replication::effects::ScriptImages,
        rows: impl IntoIterator<Item = (&'k [u8], usize)>,
    ) -> io::Result<()> {
        for (scope_key, index) in rows {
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

    fn set_tracked(
        &mut self,
        index: usize,
        change: Change<Vec<u8>>,
        track: impl FnOnce(&Self, usize) -> crate::client::tracking::Change,
    ) -> bool {
        if matches!(change, Change::Keep) {
            return false;
        }
        let protection = self.entry(index).map(|row| row.no_evict);
        if protection.is_none() && matches!(change, Change::Delete) {
            return false;
        }
        // Reserve tracking only for a real write, before changing the private row.
        let tracking = track(self, index);
        let absolute = self.offset + index;
        self.patches.remove(&absolute);
        self.changes[absolute] = match change {
            Change::Put { value, expires_at } => {
                let access = match (protection, &mut self.changes[absolute]) {
                    (None, _) => {
                        nazo_state::AccessMetadata::Word(nazo_state::AccessConfig::modified_word(0))
                    }
                    (Some(_), TransactionEdit::Put { access, .. }) => std::mem::take(access),
                    _ => Default::default(),
                };
                TransactionEdit::Put {
                    value,
                    expires_at,
                    no_evict: protection.unwrap_or(false),
                    access,
                }
            }
            Change::Delete if self.members.is_some_and(|s| s.clear_replacement(absolute)) => {
                Change::Keep.into()
            }
            other => other.into(),
        };
        tracking.commit();
        true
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
        let due = self.expired.get(&absolute) == Some(&true)
            || self
                .original
                .get(absolute)
                .copied()
                .flatten()
                .is_some_and(|entry| entry.expires_at.is_some_and(|at| at <= self.at));
        // The snapshot's expiry belongs to the original row. A transfer can
        // replace it without a prior lookup, so a later read must not reclaim
        // that replacement on the strength of the old observation.
        due && matches!(
            self.changes.get(absolute),
            Some(TransactionEdit::Value(Change::Keep) | TransactionEdit::Touch)
        )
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

    fn set(&mut self, index: usize, change: Change<Vec<u8>>) -> bool {
        self.set_tracked(index, change, Self::tracked_change)
    }

    fn put_object(
        &mut self,
        index: usize,
        value: Vec<u8>,
        expires_at: Option<Instant>,
        no_evict: bool,
    ) -> io::Result<()> {
        self.set(index, Change::Put { value, expires_at });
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
    fn patch(&mut self, index: usize, patch: nazo_state::BytePatch) -> io::Result<bool> {
        let entry = self
            .entry(index)
            .ok_or_else(|| io::Error::other("byte patch requires a live value"))?;
        patch.validate(entry.value)?;
        if patch.is_empty() {
            return Ok(false);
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
        Ok(true)
    }
    fn touch(&mut self, index: usize, _live: bool) {
        let tracking = self.tracked_change(index);
        let current = &mut self.changes[self.offset + index];
        if matches!(current, TransactionEdit::Value(Change::Keep)) {
            *current = TransactionEdit::Touch;
        } else if let TransactionEdit::Representation { value, expires_at } = current {
            let (value, expires_at) = (std::mem::take(value), *expires_at);
            *current = Change::Put { value, expires_at }.into();
        }
        tracking.commit();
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
        let Some(entry) = self
            .entry(index)
            .filter(|entry| entry.expires_at == expires_at)
        else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid representation update",
            ));
        };
        let no_evict = entry.no_evict;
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

    fn expire_live(&mut self, index: usize, at: Option<Instant>) {
        if !self.replay && at.is_some_and(|at| at <= self.at) {
            self.set(index, Change::Delete);
            return;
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
    }
}

#[cfg(all(test, feature = "lua"))]
#[path = "../tests/unit/transaction/script_admission.rs"]
mod script_admission_tests;
