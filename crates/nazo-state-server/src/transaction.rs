//! Connection-local MULTI queue over a single atomic store write set.
use crate::{
    blocking_list::Operation,
    engine::{Engine, execute_version},
    pipeline::{Rows, Staged},
    resp::{self, Args, error},
    resp_codec::RespVersion,
};
use nazo_state::{Change, DatabaseId, EntryRef, KeyWatch, MAX_WRITE_KEYS, TransactionEdit};
use std::{io, time::Instant};

const QUEUE_BYTES: usize = 256 * 1024;

#[derive(Default)]
pub(super) struct Transaction {
    commands: Vec<Command>,
    bytes: usize,
    poisoned: bool,
}

// WATCH stores physical keys because SELECT outside MULTI does not unwatch.
#[derive(Default)]
pub(super) struct Watches(Vec<(Vec<u8>, KeyWatch)>);

impl Watches {
    pub(super) fn register(&mut self, db: &impl Engine, id: u64, args: Args<'_>) -> io::Result<()> {
        let mut pending = Vec::<Vec<u8>>::new();
        for key in args.tail(1) {
            if key.len() > 4096 {
                return Err(io::Error::other("watch key too large"));
            }
            DatabaseId(id).with_key(key, |physical| -> io::Result<()> {
                if !self.0.iter().any(|(key, _)| key == physical)
                    && !pending.iter().any(|key| key == physical)
                {
                    if pending.len() + self.0.len() == MAX_WRITE_KEYS {
                        return Err(io::Error::other("watch key limit exceeded"));
                    }
                    pending.push(physical.to_vec());
                }
                Ok(())
            })?;
        }
        let refs: Vec<_> = pending.iter().map(Vec::as_slice).collect();
        let tokens = db.watch_keys(&refs)?;
        self.0.extend(pending.into_iter().zip(tokens));
        Ok(())
    }
}

struct Command {
    data: Vec<u8>,
    spans: Vec<(usize, usize)>,
    keys: Keys,
}

enum Keys {
    Select,
    Transfer,
    Script,
    None,
    One(usize),
    All,
    Alternating,
    CountedPairs,
    Triples,
    Pair,
    AllButLast,
    BlockingList,
    Streams,
}

fn plan(a: Args<'_>) -> Result<Keys, &'static str> {
    // Queue-time checks only choose the locked keys and enforce arity.
    // Options, value types and execution semantics stay in the ordinary
    // command evaluator and can fail independently in the EXEC reply.
    let raw = a.at(0);
    let mut name = [0; 16];
    let name = name
        .get_mut(..raw.len())
        .ok_or("command not supported in MULTI")?;
    name.copy_from_slice(raw);
    name.make_ascii_uppercase();
    let name: &[u8] = name;
    let n = a.len();
    let one = Keys::One(1);
    let (keys, valid) = match name {
        b"DELEX" => (one, n >= 2),
        b"DIGEST" => (one, n == 2),
        b"UNWATCH" => (Keys::None, n == 1),
        b"RENAME" | b"RENAMENX" | b"MOVE" => (Keys::Transfer, n == 3),
        b"COPY" => (Keys::Transfer, n >= 3),
        b"SELECT" => (Keys::Select, n == 2),
        b"JSON.MSET" => (Keys::Triples, n >= 4 && (n - 1).is_multiple_of(3)),
        b"JSON.MGET" => (Keys::AllButLast, n >= 3),
        b"JSON.MERGE" => (one, n == 4),
        b"JSON.SET" => (one, n >= 4),
        b"JSON.OBJKEYS" | b"JSON.RESP" => (one, n >= 2),
        b"JSON.ARRINDEX" => (one, n >= 4),
        b"JSON.CLEAR" | b"JSON.ARRPOP" => (one, n >= 2),
        b"JSON.TOGGLE" => (one, n == 3),
        b"JSON.STRAPPEND" | b"JSON.ARRAPPEND" => (one, n >= 3),
        b"JSON.ARRTRIM" | b"JSON.ARRINSERT" => (one, n >= 5),
        b"JSON.NUMINCRBY" | b"JSON.NUMMULTBY" | b"JSON.NUMPOWBY" => (one, n == 4),
        b"JSON.GET" | b"JSON.DEL" | b"JSON.FORGET" | b"JSON.TYPE" | b"JSON.ARRLEN"
        | b"JSON.STRLEN" | b"JSON.OBJLEN" => (one, n >= 2),
        b"WAIT" => (Keys::None, n == 3),
        b"WAITAOF" => (Keys::None, n == 4),
        b"TIME" => (Keys::None, n == 1),
        b"PING" => (Keys::None, n <= 2),
        b"MGET" | b"DEL" | b"UNLINK" | b"TOUCH" | b"EXISTS" => (Keys::All, n >= 2),
        b"BLPOP" | b"BRPOP" => (Keys::BlockingList, n >= 3),
        b"BLMOVE" => (Keys::BlockingList, n == 6),
        b"LMOVE" => (Keys::BlockingList, n == 5),
        b"LMOVEM" => (Keys::BlockingList, n == 5 || n == 8),
        b"BLMOVEM" => (Keys::BlockingList, n == 6 || n == 9),
        b"BRPOPLPUSH" => (Keys::BlockingList, n == 4),
        b"RPOPLPUSH" => (Keys::BlockingList, n == 3),
        b"BLMPOP" => (Keys::BlockingList, n >= 5),
        b"MSETEX" => (Keys::CountedPairs, n >= 4),
        b"MSET" | b"MSETNX" => (Keys::Alternating, n >= 3 && !n.is_multiple_of(2)),
        b"GET" | b"TTL" | b"PTTL" | b"STRLEN" | b"INCR" | b"DECR" | b"GETDEL" | b"TYPE"
        | b"HLEN" | b"HGETALL" | b"LPOP" | b"RPOP" | b"LLEN" | b"SCARD" | b"SMEMBERS"
        | b"ZCARD" | b"XLEN" | b"BITCOUNT" | b"VCARD" | b"VDIM" => (one, n == 2),
        b"INCRBY" | b"DECRBY" | b"GETSET" | b"SETNX" | b"APPEND" | b"HGET" | b"HEXISTS"
        | b"LINDEX" | b"SISMEMBER" | b"ZSCORE" | b"GETBIT" | b"VREM" => (one, n == 3),
        b"SETEX" | b"PSETEX" | b"SETRANGE" | b"GETRANGE" | b"LRANGE" | b"SETBIT" => (one, n == 4),
        b"SET" | b"LPUSH" | b"RPUSH" | b"SADD" | b"SREM" | b"ZREM" | b"HDEL" | b"XDEL" => {
            (one, n >= 3)
        }
        b"HSET" | b"HMSET" | b"ZADD" => (one, n >= 4 && n.is_multiple_of(2)),
        b"ZRANGE" => (one, n == 4 || n == 5),
        b"XRANGE" | b"XREVRANGE" => (one, n >= 4),
        b"EVAL" | b"EVALSHA" | b"EVAL_RO" | b"EVALSHA_RO" | b"FCALL" | b"FCALL_RO" => {
            (Keys::Script, n >= 3)
        }
        b"SCRIPT" | b"FUNCTION" => (Keys::Script, n >= 2),
        b"PERSIST" | b"EXPIRETIME" | b"PEXPIRETIME" => (one, n == 2),
        b"GETEX" => (one, n >= 2),
        b"EXPIRE" | b"PEXPIRE" | b"EXPIREAT" | b"PEXPIREAT" => (one, n >= 3),
        b"VADD" => (one, n >= 5),
        b"VSIM" => (one, n >= 4),
        b"VINFO" => (one, n == 2),
        b"VGETATTR" | b"VISMEMBER" => (one, n == 3),
        b"VSETATTR" => (one, n == 4),
        b"VEMB" | b"VLINKS" => (one, n >= 3),
        b"VRANDMEMBER" => (one, n >= 2),
        b"VRANGE" => (one, n >= 4),
        b"XADD" => (one, n >= 5),
        b"XREAD" => (Keys::Streams, n >= 4),
        b"XREADGROUP" => (Keys::Streams, n >= 7),
        b"XTRIM" => (one, n >= 4),
        b"TS.CREATERULE" => (Keys::Pair, n >= 6),
        b"TS.DELETERULE" => (Keys::Pair, n == 3),
        b"TS.MADD" => (Keys::Triples, n >= 4 && (n - 1).is_multiple_of(3)),
        b"TS.CREATE" | b"TS.ALTER" | b"TS.GET" | b"TS.INFO" => (one, n >= 2),
        b"TS.INCRBY" | b"TS.DECRBY" => (one, n >= 3),
        b"TS.ADD" | b"TS.RANGE" | b"TS.REVRANGE" | b"TS.DEL" => (one, n >= 4),
        b"XSETID" => (one, n >= 3),
        b"XCFGSET" => (one, n >= 2),
        b"XIDMPRECORD" => (one, n == 5),
        b"XACK" => (one, n >= 4),
        b"XNACK" => (one, n >= 7),
        b"XACKDEL" => (one, n >= 6),
        b"XDELEX" => (one, n >= 5),
        b"XPENDING" => (one, n == 3 || (6..=9).contains(&n)),
        b"XCLAIM" | b"XAUTOCLAIM" => (one, n >= 6),
        b"XINFO" => {
            let subcommand = a.get(1).unwrap_or_default();
            let valid = if subcommand.eq_ignore_ascii_case(b"GROUPS") {
                n == 3
            } else if subcommand.eq_ignore_ascii_case(b"CONSUMERS") {
                n == 4
            } else if subcommand.eq_ignore_ascii_case(b"STREAM") {
                matches!(n, 3 | 4 | 6)
            } else {
                return Err("stream info subcommand not supported in MULTI");
            };
            (Keys::One(2), valid)
        }
        b"XGROUP" => {
            let subcommand = a.get(1).unwrap_or_default();
            let n_valid = if subcommand.eq_ignore_ascii_case(b"CREATE") {
                (5..=8).contains(&n)
            } else if subcommand.eq_ignore_ascii_case(b"SETID") {
                n == 5 || n == 7
            } else if subcommand.eq_ignore_ascii_case(b"DESTROY") {
                n == 4
            } else if subcommand.eq_ignore_ascii_case(b"CREATECONSUMER")
                || subcommand.eq_ignore_ascii_case(b"DELCONSUMER")
            {
                n == 5
            } else {
                return Err("stream group subcommand not supported in MULTI");
            };
            (Keys::One(2), n_valid)
        }
        _ => return Err("command not supported in MULTI"),
    };
    valid.then_some(keys).ok_or("wrong number of arguments")
}

impl Transaction {
    pub(super) fn poison(&mut self) {
        self.poisoned = true;
    }
    pub(super) fn queue(&mut self, args: Args<'_>, out: &mut Vec<u8>) {
        let Ok(keys) = plan(args).inspect_err(|reason| {
            self.poisoned = true;
            if *reason == "wrong number of arguments" {
                resp::wrong_arity(out, args.at(0));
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
        if self.commands.len() == MAX_WRITE_KEYS || self.bytes + footprint > QUEUE_BYTES {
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

    pub(super) fn execute(
        self,
        db: &impl Engine,
        connection_db: &mut u64,
        ver: RespVersion,
        watches: Option<&Watches>,
        waiters: &crate::session::Waiters,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        if self.poisoned {
            error(
                out,
                "-EXECABORT Transaction discarded because of previous errors.",
            );
            return Ok(());
        }
        let mut discovered = Vec::<(u64, Vec<u8>)>::new();
        let has_series = self.commands.iter().any(|cmd| {
            cmd.args()
                .at(0)
                .get(..3)
                .is_some_and(|p| p.eq_ignore_ascii_case(b"TS."))
        });

        let use_catalog = self.commands.iter().any(|c| {
            matches!(c.keys, Keys::Script) && crate::script::uses_functions(c.args().at(0))
        });
        loop {
            let mut missing = None;
            let mut qualified = Vec::new();
            qualified.extend(discovered.iter().map(|(id, key)| (*id, key.as_slice())));
            let mut selected = *connection_db;
            let mut blocking = Vec::new();
            // An invalid queued SELECT is an execution-time error. Later commands
            // retain the previous DB. Compute the same route before taking locks.
            for (i, command) in self.commands.iter().enumerate() {
                let args = command.args();
                match command.keys {
                    Keys::Select => {
                        if let Ok(id) = waiters.databases.select(args.at(1)) {
                            selected = id;
                        }
                    }
                    Keys::Transfer => {
                        if let Ok(op) =
                            crate::transfer::Transfer::parse(args, selected, waiters.databases)
                        {
                            qualified.extend([op.source, op.destination]);
                        }
                    }
                    Keys::None => {}
                    Keys::Pair => qualified.extend(args.tail(1).take(2).map(|key| (selected, key))),
                    Keys::One(index) => qualified.push((selected, args.at(index))),
                    Keys::All => qualified.extend(args.tail(1).map(|key| (selected, key))),
                    Keys::AllButLast => qualified
                        .extend(args.tail(1).take(args.len() - 2).map(|key| (selected, key))),
                    Keys::Triples => {
                        qualified.extend(args.tail(1).step_by(3).map(|key| (selected, key)))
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
                    Keys::Script => {
                        if !args.at(0).eq_ignore_ascii_case(b"SCRIPT")
                            && let Ok(n) = crate::script::numkeys(args)
                        {
                            qualified.extend(args.tail(3).take(n).map(|key| (selected, key)));
                        }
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
            }
            for (i, db, op) in &blocking {
                if let Ok(op) = op {
                    qualified.extend(op.declare(self.commands[*i].args()).map(|key| (*db, key)));
                }
            }
            qualified.sort_unstable();
            qualified.dedup();
            if qualified.len() + usize::from(use_catalog) > MAX_WRITE_KEYS {
                error(out, "-EXECABORT transaction key limit exceeded");
                return Ok(());
            }
            let keys: Vec<_> = qualified.iter().map(|&(_, key)| key).collect();
            let mut reply = Vec::new();
            reply.extend_from_slice(resp::numeric_line(
                &mut [0; 24],
                b'*',
                self.commands.len() as i64,
            ));
            let mut final_db = *connection_db;
            let mut commit = |physical: &[&[u8]]| {
                let mut locked = Vec::new();
                let physical = if use_catalog || watches.is_some() {
                    locked.extend_from_slice(physical);
                    if use_catalog {
                        locked.push(crate::script::CATALOG);
                    }
                    if let Some(watches) = watches {
                        for (key, _) in &watches.0 {
                            if !locked.contains(&key.as_slice()) {
                                locked.push(key);
                            }
                        }
                    }
                    if locked.len() > MAX_WRITE_KEYS {
                        reply.clear();
                        error(&mut reply, "-EXECABORT transaction key limit exceeded");
                        return Ok((true, 0));
                    }
                    &locked
                } else {
                    physical
                };
                db.commit_commands(physical, |original| {
                    let at = Instant::now();
                    // All watched keys, including those in other DBs and not
                    // mentioned by any queued command, are locked here.
                    if watches.is_some_and(|w| w.0.iter().any(|(_, token)| !token.unchanged_at(at)))
                    {
                        return Ok((
                            (0..original.len()).map(|_| Change::Keep.into()).collect(),
                            (false, 0),
                        ));
                    }
                    // Discover compaction destinations under the source locks,
                    // before any queued command has observable effects.
                    if has_series {
                        for ((db, _), entry) in qualified.iter().zip(original) {
                            if let Some(row) = entry {
                                for dest in
                                    nazo_state::native::timeseries::TimeSeries::related(row.value)?
                                {
                                    if qualified.binary_search(&(*db, dest)).is_err() {
                                        missing = Some((*db, dest.to_vec()));
                                        return Ok((
                                            (0..original.len())
                                                .map(|_| Change::Keep.into())
                                                .collect(),
                                            (false, 0),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    let mut rows = AtomicRows::new(original, at);
                    let mut blocking = blocking.iter().map(|(_, _, op)| op);
                    let mut replayable = true;
                    let mut current = *connection_db;
                    let mut range = db_range(&qualified, current);
                    rows.offset = range.start;
                    for command in &self.commands {
                        let args = command.args();
                        if matches!(command.keys, Keys::Select) {
                            match waiters.databases.select(args.at(1)) {
                                Ok(id) => {
                                    current = id;
                                    range = db_range(&qualified, current);
                                    rows.offset = range.start;
                                    reply.extend_from_slice(resp::OK);
                                }
                                Err(reason) => error(&mut reply, reason),
                            }
                            continue;
                        }
                        if matches!(command.keys, Keys::Transfer) {
                            match crate::transfer::Transfer::parse(args, current, waiters.databases)
                            {
                                Ok(op) => {
                                    rows.offset = 0;
                                    op.apply(
                                        &mut rows,
                                        qualified.binary_search(&op.source).unwrap(),
                                        qualified.binary_search(&op.destination).unwrap(),
                                        &mut reply,
                                    )?;
                                    rows.offset = range.start;
                                }
                                Err(e) => error(&mut reply, e),
                            }
                            continue;
                        }
                        let keys = &keys[range.clone()];
                        if crate::replication::is_wait(args.at(0)) {
                            crate::replication::wait(args, false, &mut reply);
                            continue;
                        }
                        if args.at(0).eq_ignore_ascii_case(b"UNWATCH") {
                            reply.extend_from_slice(resp::OK);
                            continue;
                        }
                        let close = if matches!(command.keys, Keys::Script) {
                            let prepared = if crate::script::uses_functions(args.at(0)) {
                                rows.offset = qualified.len();
                                // Catalog mutations and captured Lua upvalues are process state.
                                // Replaying one after a later computed-key miss would run it twice.
                                replayable = false;
                                let program = crate::script::staged_library(
                                    &Staged::new(&[crate::script::CATALOG], &mut rows),
                                    args,
                                    &waiters.scripts,
                                    ver,
                                    &mut reply,
                                )?;
                                rows.offset = range.start;
                                if program.is_none() {
                                    continue;
                                }
                                program
                            } else {
                                None
                            };
                            if let Some(key) = crate::script::eval_staged(
                                &Staged::new(keys, &mut rows),
                                args,
                                &waiters.scripts,
                                ver,
                                prepared,
                                &mut reply,
                            ) && replayable
                            {
                                missing = Some((current, key));
                                return Ok((
                                    (0..original.len()).map(|_| Change::Keep.into()).collect(),
                                    (false, 0),
                                ));
                            }
                            false
                        } else if matches!(command.keys, Keys::BlockingList) {
                            match blocking.next().expect("planned blocking operation") {
                                Ok(op) => {
                                    op.immediate(args, keys, &mut rows, at, ver, &mut reply)?
                                }
                                Err(reason) => error(&mut reply, reason),
                            }
                            false
                        } else {
                            execute_version(&Staged::new(keys, &mut rows), args, &mut reply, ver)?
                        };
                        if close || reply.len() > resp::MAX_FRAME {
                            return Err(io::Error::other(
                                "transaction result exceeds service limit",
                            ));
                        }
                    }
                    final_db = current;
                    Ok((rows.changes, (true, rows.list_pushes)))
                })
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
            if let Some(key) = missing {
                discovered.push(key);
                continue;
            }
            if committed {
                *connection_db = final_db;
                // Wake only after the one atomic store operation has returned.
                // A later staged pop/delete may have consumed the list already;
                // the broker always rechecks availability before serving.
                while list_pushes != 0 {
                    let index = list_pushes.trailing_zeros() as usize;
                    waiters
                        .lists
                        .pushed(DatabaseId(qualified[index].0), keys[index]);
                    list_pushes &= list_pushes - 1;
                }
                out.extend_from_slice(&reply);
            } else {
                out.extend_from_slice(match ver {
                    RespVersion::Resp2 => b"*-1\r\n",
                    RespVersion::Resp3 => b"_\r\n",
                });
            }
            return Ok(());
        }
    }
}

fn db_range(keys: &[(u64, &[u8])], db: u64) -> std::ops::Range<usize> {
    keys.partition_point(|&(id, _)| id < db)..keys.partition_point(|&(id, _)| id <= db)
}

impl Command {
    fn args(&self) -> Args<'_> {
        Args::from_spans(&self.data, &self.spans)
    }
}

pub(super) struct AtomicRows<'a> {
    original: &'a [Option<EntryRef<'a, [u8]>>],
    pub(super) changes: Vec<TransactionEdit>,
    at: Instant,
    pub(super) list_pushes: u64,
    offset: usize,
}

impl<'a> AtomicRows<'a> {
    pub(super) fn new(original: &'a [Option<EntryRef<'a, [u8]>>], at: Instant) -> Self {
        Self {
            original,
            at,
            list_pushes: 0,
            offset: 0,
            changes: (0..original.len()).map(|_| Change::Keep.into()).collect(),
        }
    }
}

impl Rows for AtomicRows<'_> {
    fn command_time(&self) -> Instant {
        self.at
    }
    fn entry(&self, index: usize) -> Option<EntryRef<'_, [u8]>> {
        let index = self.offset + index;
        let value = match self.changes.get(index)? {
            TransactionEdit::Value(Change::Keep) => self.original[index]?,
            TransactionEdit::Expiration(at) => EntryRef {
                value: self.original[index]?.value,
                expires_at: *at,
            },
            TransactionEdit::Value(Change::Put { value, expires_at }) => EntryRef {
                value: value.as_slice(),
                expires_at: *expires_at,
            },
            TransactionEdit::Value(Change::Delete) => return None,
        };
        if value.expires_at.is_some_and(|d| d <= self.at) {
            None
        } else {
            Some(value)
        }
    }

    fn set(&mut self, index: usize, change: Change<Vec<u8>>) -> io::Result<()> {
        if !matches!(change, Change::Keep)
            && (!matches!(change, Change::Delete) || self.entry(index).is_some())
        {
            self.changes[self.offset + index] = change.into();
        }
        Ok(())
    }

    fn list_pushed(&mut self, index: usize) {
        const _: () = assert!(MAX_WRITE_KEYS <= u64::BITS as usize);
        self.list_pushes |= 1u64 << (self.offset + index);
    }

    fn expire(&mut self, index: usize, at: Option<Instant>) -> io::Result<()> {
        if self.entry(index).is_none() {
            return Ok(());
        }
        if at.is_some_and(|at| at <= self.at) {
            return self.set(index, Change::Delete);
        }
        match &mut self.changes[self.offset + index] {
            TransactionEdit::Value(Change::Put { expires_at, .. }) => *expires_at = at,
            edit => *edit = TransactionEdit::Expiration(at),
        }
        Ok(())
    }
}
