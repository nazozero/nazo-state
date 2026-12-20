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
    execute_nested,
    function_vm::{Mutation, RestorePolicy, Worker},
    replies, vm,
};

#[derive(Default)]
pub(crate) struct Functions(Mutex<Option<Arc<Worker>>>);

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

fn publish(db: &impl Engine, raw: Vec<u8>) -> io::Result<()> {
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

impl Functions {
    fn worker(&self, db: &impl Engine) -> io::Result<Arc<Worker>> {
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
                worker.load(src, false).map_err(io::Error::other)?;
            }
        }
        *slot = Some(worker.clone());
        Ok(worker)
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
        "    Report library and function counts while the Lua owner is idle.",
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

fn stats(out: &mut Vec<u8>, version: RespVersion, libraries: usize, functions: usize) {
    let map = |out: &mut Vec<u8>, count| match version {
        RespVersion::Resp2 => resp::array(out, 2 * count),
        RespVersion::Resp3 => resp::aggregate_header(out, b'%', count),
    };
    let label = |out: &mut Vec<u8>, key: &[u8]| {
        resp::bulk(out, Some(key));
    };
    map(out, 2);
    label(out, b"running_script");
    out.extend_from_slice(if version == RespVersion::Resp3 {
        b"_\r\n"
    } else {
        resp::NIL
    });
    label(out, b"engines");
    map(out, 1);
    label(out, b"LUA");
    map(out, 2);
    label(out, b"libraries_count");
    resp::int(out, libraries as i64);
    label(out, b"functions_count");
    resp::int(out, functions as i64);
}

pub(super) fn dispatch(
    db: &impl Engine,
    database: u64,
    waiters: &Waiters,
    version: RespVersion,
    a: Args<'_>,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    // The catalog uses the same atomic commit as script data. The caller
    // has already excluded cluster, replication and replay.
    if !db.atomic_commands() {
        resp::error(out, "-ERR Lua functions require standalone atomic commands");
        return Ok(());
    }
    if a.at(0).eq_ignore_ascii_case(b"FUNCTION") {
        let sub = a.get(1).unwrap_or_default();
        if a.len() == 2 {
            if sub.eq_ignore_ascii_case(b"HELP") {
                help(out);
                return Ok(());
            }
            if sub.eq_ignore_ascii_case(b"STATS") {
                match waiters.functions.worker(db)?.counts()? {
                    Some((libraries, functions)) => stats(out, version, libraries, functions),
                    None => resp::error(out, "-BUSY Lua function owner is busy"),
                }
                return Ok(());
            }
        }
        if sub.eq_ignore_ascii_case(b"DUMP") && a.len() == 2 {
            let data = match catalog(db)? {
                Some(data) => data,
                None => codec::encode(&[], codec::MAX_LIBRARIES, codec::MAX_BYTES)?,
            };
            resp::bulk(out, Some(&data));
            return Ok(());
        }
        if sub.eq_ignore_ascii_case(b"LOAD") {
            let replace = a.len() == 4 && a.at(2).eq_ignore_ascii_case(b"REPLACE");
            if !(a.len() == 3 || replace) {
                resp::error(out, "-ERR invalid FUNCTION LOAD arguments");
                return Ok(());
            }
            let source = a.at(if replace { 3 } else { 2 });
            if source.len() > codec::MAX_SOURCE {
                resp::error(out, "-ERR function library source exceeds byte limit");
                return Ok(());
            }
            match waiters
                .functions
                .worker(db)?
                .load_with(source.to_vec(), replace, |raw| publish(db, raw))
            {
                Ok(name) => {
                    resp::bulk(out, Some(&name));
                }
                Err(error) => replies::line(out, b"-ERR ", error.as_bytes()),
            }
            return Ok(());
        }
        if sub.eq_ignore_ascii_case(b"LIST") {
            let mut code = false;
            let mut pattern = None;
            let mut index = 2;
            while index < a.len() {
                let option = a.at(index);
                index += 1;
                if option.eq_ignore_ascii_case(b"WITHCODE") && !code {
                    code = true;
                } else if option.eq_ignore_ascii_case(b"LIBRARYNAME")
                    && pattern.is_none()
                    && let Some(raw) = a.get(index).filter(|p| p.len() <= codec::MAX_SOURCE)
                {
                    pattern = Some(raw.to_ascii_lowercase());
                    index += 1;
                } else {
                    resp::error(out, "-ERR invalid FUNCTION LIST arguments");
                    return Ok(());
                }
            }
            let response = waiters.functions.worker(db)?.list(pattern, code, version)?;
            out.extend_from_slice(&response);
            return Ok(());
        }
        let mutation = if sub.eq_ignore_ascii_case(b"RESTORE") && (3..=4).contains(&a.len()) {
            let policy = a.get(3).unwrap_or(b"APPEND");
            let policy = if policy.eq_ignore_ascii_case(b"APPEND") {
                RestorePolicy::Append
            } else if policy.eq_ignore_ascii_case(b"REPLACE") {
                RestorePolicy::Replace
            } else if policy.eq_ignore_ascii_case(b"FLUSH") {
                RestorePolicy::Flush
            } else {
                resp::error(
                    out,
                    "-ERR Wrong restore policy given, value should be either FLUSH, APPEND or REPLACE.",
                );
                return Ok(());
            };
            let sources = match codec::decode(a.at(2), codec::MAX_LIBRARIES, codec::MAX_BYTES) {
                Ok(sources) => sources,
                Err(error) => {
                    replies::line(out, b"-ERR ", error.to_string().as_bytes());
                    return Ok(());
                }
            };
            Mutation::Restore { sources, policy }
        } else if sub.eq_ignore_ascii_case(b"DELETE") && a.len() == 3 {
            if a.at(2).len() > codec::MAX_SOURCE {
                resp::error(out, "-ERR Library not found");
                return Ok(());
            }
            Mutation::Remove(a.at(2).to_vec())
        } else if sub.eq_ignore_ascii_case(b"FLUSH") && (2..=3).contains(&a.len()) {
            let mode = a.get(2).unwrap_or(b"SYNC");
            let asynchronous = mode.eq_ignore_ascii_case(b"ASYNC");
            if !asynchronous && !mode.eq_ignore_ascii_case(b"SYNC") {
                resp::error(out, "-ERR invalid FUNCTION FLUSH mode");
                return Ok(());
            }
            Mutation::Flush { asynchronous }
        } else {
            resp::error(
                out,
                "-ERR invalid or unsupported FUNCTION subcommand or arguments",
            );
            return Ok(());
        };
        match waiters
            .functions
            .worker(db)?
            .mutate(mutation, |raw| publish(db, raw))
        {
            Ok(_) => out.extend_from_slice(resp::OK),
            Err(error) => replies::line(out, b"-ERR ", error.as_bytes()),
        }
        return Ok(());
    }
    if a.len() < 3 {
        resp::wrong_arity(out, a.at(0));
        return Ok(());
    }
    let Some(count) = std::str::from_utf8(a.at(2))
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n <= nazo_state::MAX_WRITE_KEYS && n <= a.len() - 3)
    else {
        resp::error(out, "-ERR invalid number of function keys");
        return Ok(());
    };
    if a.len() - 3 > vm::MAX_ARGUMENTS
        || a.tail(3)
            .try_fold(0usize, |sum, arg| {
                sum.checked_add(arg.len())
                    .filter(|size| *size <= vm::MAX_BYTES)
            })
            .is_none()
        || a.at(1).len() > codec::MAX_SOURCE
    {
        resp::error(out, "-ERR function arguments exceed budget");
        return Ok(());
    }
    let worker = waiters.functions.worker(db)?;
    let invocation = match worker.reserve() {
        Ok(invocation) => invocation,
        Err(_) => {
            resp::error(out, "-BUSY Lua function owner is busy");
            return Ok(());
        }
    };
    let original: Vec<_> = (3..3 + count).map(|i| a.at(i)).collect();
    let mut keys = original.clone();
    keys.sort_unstable();
    keys.dedup();
    let reply = crate::transaction::script_rows(db, database, waiters, &keys, |rows| {
        let result = invocation.call(
            a.at(1).to_vec(),
            original.into_iter().map(<[u8]>::to_vec).collect(),
            a.tail(3 + count).map(<[u8]>::to_vec).collect(),
            version,
            a.at(0).eq_ignore_ascii_case(b"FCALL_RO"),
            |args, inner, read_only| execute_nested(rows, &keys, read_only, args, inner),
        )?;
        Ok(match result {
            Ok(reply) => reply,
            Err(error) => {
                let mut reply = Vec::new();
                replies::line(&mut reply, b"-ERR ", error.as_bytes());
                reply
            }
        })
    })?;
    out.extend_from_slice(&reply);
    Ok(())
}
