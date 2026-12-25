//! Standalone function command admission and canonical source catalog.
use crate::engine::Engine;
use crate::rdb::function_payload as codec;
use crate::resp::{self, Args};
use crate::resp_codec::RespVersion;
use crate::session::Waiters;
use nazo_state::{Change, TransactionEdit};
use std::io;
use std::sync::{Arc, Mutex};

use super::{
    execute_nested_controlled,
    function_vm::{CatalogExec, Invocation, Mutation, RestorePolicy, Worker},
    replies, vm,
};

#[derive(Default)]
pub(crate) struct Functions(Mutex<Option<Arc<Worker>>>);

/// A persisted Lua source may no longer be executable under this VM version.
/// It is a binding error, not a failed native storage operation.
#[derive(Debug)]
struct CatalogLoadError(String);

impl std::fmt::Display for CatalogLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "stored Lua function catalog cannot be loaded: {}",
            self.0
        )
    }
}
impl std::error::Error for CatalogLoadError {}

fn catalog(db: &impl Engine) -> io::Result<Option<Vec<u8>>> {
    db.commit_lookup(&[codec::KEY], |rows, _| {
        let raw = if let Some(row) = rows[0] {
            if row.expires_at.is_some() || !row.no_evict {
                return Err(io::Error::other("Lua function catalog is not protected"));
            }
            Some(row.value.to_vec())
        } else {
            None
        };
        Ok((vec![Change::Keep.into()], raw))
    })
}

fn write_catalog(db: &impl Engine, raw: Vec<u8>) -> io::Result<()> {
    db.commit_lookup(&[codec::KEY], |_, _| {
        Ok((
            vec![TransactionEdit::Put {
                value: raw,
                no_evict: true,
                expires_at: None,
                access: Default::default(),
            }],
            (),
        ))
    })
}

#[cfg(feature = "replication")]
fn catalog_effect(bundle: &[u8]) -> [&[u8]; 4] {
    [b"FUNCTION", b"RESTORE", bundle, b"FLUSH"]
}

fn publish(db: &impl Engine, raw: Vec<u8>) -> io::Result<()> {
    #[cfg(feature = "replication")]
    let canonical = crate::replication::effects::collecting().then(|| raw.clone());
    write_catalog(db, raw)?;
    // The Lua owner must not publish before this turn's WAL write is confirmed.
    db.confirm_current_write()?;
    #[cfg(feature = "replication")]
    if let Some(bundle) = canonical {
        crate::replication::effects::force(&catalog_effect(&bundle));
    }
    Ok(())
}

impl Functions {
    #[cfg(feature = "replication")]
    pub(crate) fn invalidate(&self) {
        let retired = self.0.lock().unwrap().take();
        drop(retired);
    }

    pub(crate) fn worker(&self, db: &impl Engine) -> io::Result<Arc<Worker>> {
        let mut slot = self
            .0
            .lock()
            .map_err(|_| io::Error::other("Lua functions unavailable"))?;
        if let Some(w) = slot.as_ref() {
            return Ok(w.clone());
        }
        let worker = Arc::new(Worker::start()?);
        if let Some(raw) = catalog(db)? {
            let sources = codec::decode(&raw, codec::MAX_LIBRARIES, codec::MAX_BYTES)?;
            for src in sources {
                worker
                    .load(src, false)
                    .map_err(|error| io::Error::other(CatalogLoadError(error)))?;
            }
        }
        *slot = Some(worker.clone());
        Ok(worker)
    }

    fn mutate(&self, db: &impl Engine, mutation: Mutation) -> io::Result<Result<Vec<u8>, String>> {
        // An explicit whole-catalog replacement has no dependency on the old
        // VM state. It must be able to recover a valid stored source bundle
        // that a different language version cannot compile.
        let worker = if matches!(
            &mutation,
            Mutation::Flush { .. }
                | Mutation::Restore {
                    policy: RestorePolicy::Flush,
                    ..
                }
        ) {
            let mut slot = self
                .0
                .lock()
                .map_err(|_| io::Error::other("Lua functions unavailable"))?;
            if let Some(worker) = slot.as_ref() {
                worker.clone()
            } else {
                let worker = Arc::new(Worker::start()?);
                let result = worker.mutate(mutation, |raw| publish(db, raw));
                // A bad replacement or failed durable write leaves the
                // original catalog intact and the cold owner unpublished.
                if result.is_ok() {
                    *slot = Some(worker);
                }
                return Ok(result);
            }
        } else {
            self.worker(db)?
        };
        Ok(worker.mutate(mutation, |raw| publish(db, raw)))
    }
}

fn help(out: &mut Vec<u8>) {
    const LINES: &[&str] = &[
        "FUNCTION <subcommand> [<arg> [value] [opt] ...]. Subcommands are:",
        "LOAD [REPLACE] <FUNCTION CODE>",
        "    Register a Lua library.",
        "DELETE <LIBRARY NAME>",
        "    Remove a library and its functions.",
        "LIST [LIBRARYNAME PATTERN] [WITHCODE]",
        "    List matching libraries and their functions.",
        "STATS",
        "    Report library/function counts and the running function, if any.",
        "KILL",
        "    Cancel a running function before it writes.",
        "FLUSH [ASYNC|SYNC]",
        "    Remove all libraries.",
        "DUMP",
        "    Export library source in a Redis function bundle.",
        "RESTORE <PAYLOAD> [FLUSH|APPEND|REPLACE]",
        "    Import a bundle; APPEND is the default.",
        "HELP",
        "    Print this help.",
    ];
    resp::array(out, LINES.len());
    for text in LINES {
        resp::simple(out, text);
    }
}

pub(super) fn stats(
    out: &mut Vec<u8>,
    version: RespVersion,
    libraries: usize,
    functions: usize,
    running: Option<(&super::interrupt::FunctionFrame, &[u8], std::time::Duration)>,
) {
    let map = |out: &mut Vec<u8>, count| match version {
        RespVersion::Resp2 => resp::array(out, 2 * count),
        RespVersion::Resp3 => resp::aggregate_header(out, b'%', count),
    };
    let label = |out: &mut Vec<u8>, key: &[u8]| {
        resp::bulk(out, Some(key));
    };
    map(out, 2);
    label(out, b"running_script");
    if let Some((frame, name, elapsed)) = running {
        map(out, 3);
        label(out, b"name");
        label(out, name);
        label(out, b"command");
        resp::array(out, frame.argv.len());
        for arg in &frame.argv {
            label(out, arg);
        }
        label(out, b"duration_ms");
        resp::int(out, i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX));
    } else {
        out.extend_from_slice(if version == RespVersion::Resp3 {
            b"_\r\n"
        } else {
            resp::NIL
        });
    }
    label(out, b"engines");
    map(out, 1);
    label(out, b"LUA");
    map(out, 2);
    label(out, b"libraries_count");
    resp::int(out, libraries as i64);
    label(out, b"functions_count");
    resp::int(out, functions as i64);
}

/// Read-only catalog operations share parsing between standalone and EXEC.
#[derive(Clone, Copy)]
pub(crate) enum ReadControl {
    Help,
    List,
    Stats,
    Dump,
}

enum PreparedRead {
    Help,
    List {
        pattern: Option<Vec<u8>>,
        code: bool,
    },
    Stats,
    Dump,
}

impl ReadControl {
    pub(crate) fn parse(args: Args<'_>) -> Option<Self> {
        if !args.at(0).eq_ignore_ascii_case(b"FUNCTION") {
            return None;
        }
        let sub = args.get(1)?;
        [
            (b"HELP".as_slice(), Self::Help),
            (b"LIST", Self::List),
            (b"STATS", Self::Stats),
            (b"DUMP", Self::Dump),
        ]
        .into_iter()
        .find_map(|(name, read)| sub.eq_ignore_ascii_case(name).then_some(read))
    }

    pub(crate) fn arity_error(self, n: usize) -> Option<&'static [u8]> {
        if n == 2 {
            return None;
        }
        match self {
            Self::Help => Some(b"function|help"),
            Self::Stats => Some(b"function|stats"),
            Self::Dump => Some(b"function|dump"),
            Self::List => None,
        }
    }

    pub(crate) fn needs_owner(self) -> bool {
        !matches!(self, Self::Help)
    }

    fn prepare(self, args: Args<'_>, out: &mut Vec<u8>) -> Option<PreparedRead> {
        if let Some(name) = self.arity_error(args.len()) {
            resp::wrong_arity(out, name);
            return None;
        }
        Some(match self {
            Self::Help => PreparedRead::Help,
            Self::Stats => PreparedRead::Stats,
            Self::Dump => PreparedRead::Dump,
            Self::List => {
                let mut code = false;
                let mut pattern = None;
                let mut tail = args.tail(2);
                while let Some(option) = tail.next() {
                    if option.len() > codec::MAX_SOURCE {
                        resp::error(out, "-ERR function library option exceeds byte limit");
                        return None;
                    }
                    if option.eq_ignore_ascii_case(b"WITHCODE") && !code {
                        code = true;
                    } else if option.eq_ignore_ascii_case(b"LIBRARYNAME") && pattern.is_none() {
                        let Some(raw) = tail.next() else {
                            resp::error(out, "-ERR library name argument was not given");
                            return None;
                        };
                        if raw.len() > codec::MAX_SOURCE {
                            resp::error(out, "-ERR function library pattern exceeds byte limit");
                            return None;
                        }
                        pattern = Some(raw.to_ascii_lowercase());
                    } else {
                        let prefix = option.split(|byte| *byte == 0).next().unwrap_or_default();
                        replies::line(out, b"-ERR Unknown argument ", prefix);
                        return None;
                    }
                }
                PreparedRead::List { pattern, code }
            }
        })
    }

    pub(crate) fn queued(
        self,
        waiters: &Waiters,
        args: Args<'_>,
        version: RespVersion,
        invocation: &io::Result<Option<Invocation<'_>>>,
        out: &mut Vec<u8>,
        routed: bool,
    ) -> io::Result<()> {
        if let Some(reason) = super::unavailable_for_function(waiters, args, routed) {
            resp::error(out, reason);
            return Ok(());
        }
        let Some(read) = self.prepare(args, out) else {
            return Ok(());
        };
        if matches!(read, PreparedRead::Help) {
            help(out);
            return Ok(());
        }
        let Some(owner) = invocation
            .as_ref()
            .map_err(|error| io::Error::other(error.to_string()))?
        else {
            busy(out);
            return Ok(());
        };
        read.execute(owner, version, out)
    }
}

impl PreparedRead {
    fn execute(
        self,
        owner: &Invocation<'_>,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        match self {
            Self::List { pattern, code } => {
                out.extend_from_slice(&owner.list(pattern, code, version)?)
            }
            Self::Stats => {
                let (libraries, functions) = owner.counts()?;
                stats(out, version, libraries, functions, None);
            }
            Self::Dump => {
                resp::bulk(out, Some(&owner.dump()?));
            }
            Self::Help => help(out),
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(crate) enum WriteControl {
    Load,
    Restore,
    Delete,
    Flush,
}

impl WriteControl {
    pub(crate) fn parse(args: Args<'_>) -> Option<Self> {
        if !args.at(0).eq_ignore_ascii_case(b"FUNCTION") {
            return None;
        }
        let sub = args.get(1)?;
        [
            (b"LOAD".as_slice(), Self::Load),
            (b"RESTORE", Self::Restore),
            (b"DELETE", Self::Delete),
            (b"FLUSH", Self::Flush),
        ]
        .into_iter()
        .find_map(|(name, write)| sub.eq_ignore_ascii_case(name).then_some(write))
    }

    pub(crate) fn arity_error(self, n: usize) -> Option<&'static [u8]> {
        match self {
            Self::Load if n < 3 => Some(b"function|load"),
            Self::Restore if n < 3 => Some(b"function|restore"),
            Self::Delete if n != 3 => Some(b"function|delete"),
            _ => None,
        }
    }

    fn prepare(self, a: Args<'_>, out: &mut Vec<u8>) -> Option<Mutation> {
        if let Some(name) = self.arity_error(a.len()) {
            resp::wrong_arity(out, name);
            return None;
        }
        Some(match self {
            Self::Load => {
                let mut replace = false;
                for option in a.tail(2).take(a.len() - 3) {
                    if !option.eq_ignore_ascii_case(b"REPLACE") {
                        replies::line(
                            out,
                            b"-ERR Unknown option given: ",
                            &option[..option.len().min(128)],
                        );
                        return None;
                    }
                    replace = true;
                }
                let source = a.at(a.len() - 1);
                if source.len() > codec::MAX_SOURCE {
                    resp::error(out, "-ERR function library source exceeds byte limit");
                    return None;
                }
                Mutation::Load {
                    source: source.to_vec(),
                    replace,
                }
            }
            Self::Restore => {
                if a.len() > 4 {
                    resp::error(
                        out,
                        "-ERR unknown subcommand or wrong number of arguments for 'RESTORE'. Try FUNCTION HELP.",
                    );
                    return None;
                }
                let policy = match a.get(3).unwrap_or(b"APPEND") {
                    option if option.eq_ignore_ascii_case(b"APPEND") => RestorePolicy::Append,
                    option if option.eq_ignore_ascii_case(b"REPLACE") => RestorePolicy::Replace,
                    option if option.eq_ignore_ascii_case(b"FLUSH") => RestorePolicy::Flush,
                    _ => {
                        resp::error(
                            out,
                            "-ERR Wrong restore policy given, value should be either FLUSH, APPEND or REPLACE.",
                        );
                        return None;
                    }
                };
                let sources = match codec::decode(a.at(2), codec::MAX_LIBRARIES, codec::MAX_BYTES) {
                    Ok(sources) => sources,
                    Err(error) => {
                        replies::line(out, b"-ERR ", error.to_string().as_bytes());
                        return None;
                    }
                };
                Mutation::Restore { sources, policy }
            }
            Self::Delete => {
                if a.at(2).len() > codec::MAX_SOURCE {
                    resp::error(out, "-ERR Library not found");
                    return None;
                }
                Mutation::Remove(a.at(2).to_vec())
            }
            Self::Flush => {
                if a.len() > 3 {
                    resp::error(
                        out,
                        "-ERR unknown subcommand or wrong number of arguments for 'FLUSH'. Try FUNCTION HELP.",
                    );
                    return None;
                }
                let mode = a.get(2).unwrap_or(b"SYNC");
                let asynchronous = mode.eq_ignore_ascii_case(b"ASYNC");
                if !asynchronous && !mode.eq_ignore_ascii_case(b"SYNC") {
                    resp::error(out, "-ERR FUNCTION FLUSH only supports SYNC|ASYNC option");
                    return None;
                }
                Mutation::Flush { asynchronous }
            }
        })
    }

    fn reply(self, result: Result<Vec<u8>, String>, out: &mut Vec<u8>) {
        match result {
            Ok(name) if matches!(self, Self::Load) => {
                resp::bulk(out, Some(&name));
            }
            Ok(_) => out.extend_from_slice(resp::OK),
            Err(error) => replies::line(out, b"-ERR ", error.as_bytes()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn queued<'a>(
        self,
        store: &impl Engine,
        waiters: &Waiters,
        args: Args<'_>,
        invocation: &'a io::Result<Option<Invocation<'_>>>,
        transaction: &mut Option<CatalogExec<'a>>,
        out: &mut Vec<u8>,
        routed: bool,
    ) -> io::Result<bool> {
        if let Some(reason) = super::unavailable_for_function(waiters, args, routed) {
            resp::error(out, reason);
            return Ok(false);
        }
        let Some(mutation) = self.prepare(args, out) else {
            return Ok(false);
        };
        let Some(owner) = invocation
            .as_ref()
            .map_err(|error| io::Error::other(error.to_string()))?
        else {
            busy(out);
            return Ok(false);
        };
        if transaction.is_none() {
            *transaction = Some(owner.catalog_exec()?);
        }
        let transaction = transaction
            .as_mut()
            .expect("initialized catalog transaction");
        let result = match transaction.stage(mutation)? {
            Ok(prepared) => {
                #[cfg(feature = "replication")]
                let frame = store.replication_active().then(|| {
                    let mut frame = Vec::new();
                    crate::resp::command(&mut frame, &catalog_effect(&prepared.raw));
                    frame
                });
                write_catalog(store, prepared.raw)?;
                #[cfg(feature = "replication")]
                if let Some(frame) = frame {
                    store.replicate_effect(
                        frame,
                        vec![codec::KEY.to_vec()],
                        crate::replication::effects::owner(),
                    );
                }
                Ok(prepared.name)
            }
            Err(error) => Err(error),
        };
        let changed = result.is_ok();
        self.reply(result, out);
        Ok(changed)
    }
}

pub(super) fn dispatch(
    db: &impl Engine,
    database: u64,
    waiters: &Waiters,
    version: RespVersion,
    a: Args<'_>,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    match dispatch_catalog(db, database, waiters, version, a, out) {
        Err(error)
            if error
                .get_ref()
                .is_some_and(|cause| cause.is::<CatalogLoadError>()) =>
        {
            replies::line(out, b"-ERR ", error.to_string().as_bytes());
            Ok(())
        }
        result => result,
    }
}

fn dispatch_catalog(
    db: &impl Engine,
    database: u64,
    waiters: &Waiters,
    version: RespVersion,
    a: Args<'_>,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    // The catalog and script data share the same atomic commit boundary.
    if !db.atomic_commands() {
        resp::error(out, "-ERR Lua functions require standalone atomic commands");
        return Ok(());
    }
    if a.at(0).eq_ignore_ascii_case(b"FUNCTION") {
        if let Some(read) = ReadControl::parse(a) {
            return match read.prepare(a, out) {
                Some(PreparedRead::Help) => {
                    help(out);
                    Ok(())
                }
                Some(PreparedRead::Dump) => {
                    let data = match catalog(db)? {
                        Some(data) => data,
                        None => codec::encode(&[], codec::MAX_LIBRARIES, codec::MAX_BYTES)?,
                    };
                    resp::bulk(out, Some(&data));
                    Ok(())
                }
                Some(read) => match waiters.functions.worker(db)?.reserve() {
                    Ok(invocation) => read.execute(&invocation, version, out),
                    Err(_) => {
                        busy(out);
                        Ok(())
                    }
                },
                None => Ok(()),
            };
        }
        if let Some(write) = WriteControl::parse(a) {
            if let Some(mutation) = write.prepare(a, out) {
                let result = waiters.functions.mutate(db, mutation)?;
                write.reply(result, out);
            }
        } else {
            resp::error(
                out,
                "-ERR invalid or unsupported FUNCTION subcommand or arguments",
            );
        }
        return Ok(());
    }
    let Some(call) = Call::prepare(a, out) else {
        return Ok(());
    };
    let worker = waiters.functions.worker(db)?;
    let Ok(invocation) = worker.reserve() else {
        busy(out);
        return Ok(());
    };
    let reply =
        crate::transaction::script_rows(db, database, waiters, &call.keys, true, |rows, query| {
            call.run(&rows, waiters, &invocation, version, query)
        })?;
    out.extend_from_slice(&reply);
    Ok(())
}

fn busy(out: &mut Vec<u8>) {
    resp::error(out, "-BUSY Lua function owner is busy");
}

struct Call<'a> {
    args: Args<'a>,
    count: usize,
    keys: Vec<&'a [u8]>,
}

impl<'a> Call<'a> {
    fn prepare(args: Args<'a>, out: &mut Vec<u8>) -> Option<Self> {
        if args.len() < 3 {
            resp::wrong_arity(out, args.at(0));
            return None;
        }
        let count = match super::eval_key_count(args) {
            Ok(count) => count,
            Err(reason) => {
                resp::error(out, reason);
                return None;
            }
        };
        if args.len() - 3 > vm::MAX_ARGUMENTS
            || args
                .tail(3)
                .try_fold(0usize, |sum, arg| {
                    sum.checked_add(arg.len())
                        .filter(|size| *size <= vm::MAX_BYTES)
                })
                .is_none()
            || args.at(1).len() > codec::MAX_SOURCE
        {
            resp::error(out, "-ERR function arguments exceed budget");
            return None;
        }
        let mut keys: Vec<_> = args.tail(3).take(count).collect();
        keys.sort_unstable();
        keys.dedup();
        Some(Self { args, count, keys })
    }

    fn run(
        &self,
        store: &impl Engine,
        waiters: &Waiters,
        invocation: &Invocation<'_>,
        version: RespVersion,
        query: Option<&super::ScriptQuery<'_>>,
    ) -> io::Result<Vec<u8>> {
        use super::interrupt::{BUSY, FunctionFrame, Kind};
        let args = self.args;
        let frame = FunctionFrame {
            argv: args.tail(0).map(<[u8]>::to_vec).collect(),
            key_count: self.count,
            in_cluster: waiters.cluster_mode(),
            oom: crate::memory_controls::Pressure::script_oom(),
            replica: super::ScriptReplica::capture(waiters),
        };
        let Some(active) = waiters.scripts.interrupt.begin_function(frame) else {
            let mut reply = Vec::new();
            resp::error(&mut reply, BUSY);
            return Ok(reply);
        };
        let result = invocation.call_controlled(
            version,
            active.token().clone(),
            |args, inner, read_only| {
                execute_nested_controlled(
                    store,
                    &self.keys,
                    read_only,
                    args,
                    inner,
                    active.token(),
                    query,
                )
            },
        );
        let killed = active.finished_cancelled();
        let result = result?;
        if killed {
            let mut reply = Vec::new();
            resp::error(&mut reply, Kind::Function.killed_error());
            return Ok(reply);
        }
        Ok(match result {
            Ok(reply) => reply,
            Err(error) => {
                let mut reply = Vec::new();
                super::append_runtime_error(&mut reply, &error);
                reply
            }
        })
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn queued(
    store: &impl Engine,
    waiters: &Waiters,
    version: RespVersion,
    args: Args<'_>,
    out: &mut Vec<u8>,
    indexed: impl Fn(&[u8]) -> bool,
    invocation: &io::Result<Option<Invocation<'_>>>,
    routed: bool,
    query: Option<&super::ScriptQuery<'_>>,
) -> io::Result<()> {
    if let Some(reason) = super::unavailable_for_function(waiters, args, routed) {
        resp::error(out, reason);
        return Ok(());
    }
    let Some(call) = Call::prepare(args, out) else {
        return Ok(());
    };
    let Some(invocation) = invocation
        .as_ref()
        .map_err(|error| io::Error::other(error.to_string()))?
    else {
        busy(out);
        return Ok(());
    };
    if super::check_queued_keys(&call.keys, indexed, out) {
        out.extend_from_slice(&call.run(store, waiters, invocation, version, query)?);
    }
    Ok(())
}
