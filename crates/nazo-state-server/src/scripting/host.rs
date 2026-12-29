//! Admit nested commands once and use the caller's storage scope and reply sink.
use super::{MAX_REPLY_NODES, ScriptQuery, ScriptReplica, interrupt, ldb, replies};
use crate::{
    engine::{self, Engine, ReadReply},
    resp::{self, Args, MAX_FRAME},
    resp_codec::RespVersion,
};
use std::io;

pub(super) fn execute_nested_controlled(
    store: &impl Engine,
    keys: &[&[u8]],
    read_only: bool,
    argv: &[Vec<u8>],
    inner: RespVersion,
    turn: &interrupt::Turn,
    query: Option<&ScriptQuery<'_>>,
) -> io::Result<Result<replies::FunctionReply, &'static str>> {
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
        replies::FunctionReply::from_read,
        std::convert::identity,
    )
}

pub(super) struct ScriptExecution<'a, 'q> {
    pub(super) keys: &'a [&'a [u8]],
    pub(super) read_only: bool,
    pub(super) deny_oom: bool,
    pub(super) replica: ScriptReplica,
    pub(super) inner: RespVersion,
    pub(super) turn: &'a interrupt::Turn,
    pub(super) query: Option<&'a ScriptQuery<'q>>,
}

/// Consume borrowed reads before releasing their native guard. EVAL can
/// create Lua values directly, FCALL must send owned data to the VM thread.
pub(super) fn execute_nested_with<T>(
    store: &impl Engine,
    argv: &[Vec<u8>],
    execution: ScriptExecution<'_, '_>,
    emit_read: impl FnOnce(ReadReply<'_>, usize) -> T,
    finish: impl FnOnce(replies::FunctionReply) -> T,
) -> io::Result<Result<T, &'static str>> {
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
    if !crate::transaction::script_scope_supports(args, name, metadata) {
        // Use public arity only to classify a rejected plan. Some legacy
        // search commands advertise a different arity from their native plan;
        // do not use metadata to reject any plan that the engine admitted.
        if !metadata.family && !metadata.accepts_execution_arity(argv.len()) {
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
    let mut packed = None;
    let mut value = None;
    let search = crate::search::is_command(name);
    let result = if search {
        if let Some(query) = query {
            query(args, inner, &mut reply)
        } else {
            #[cfg(feature = "search")]
            crate::search::script_without_catalog(store, args, &mut reply);
            #[cfg(not(feature = "search"))]
            resp::error(
                &mut reply,
                "-ERR search catalog is not available in this script",
            );
            Ok(false)
        }
    } else {
        let _clock = crate::command_clock::ensure();
        let probe = crate::diagnostics::Probe::start(args);
        let mut direct = 0;
        // A script cannot park its transaction. Use the normal blocking read's
        // initial poll, leaving MULTI and TCP blocking policy untouched.
        let result = match name {
            #[cfg(feature = "timeseries")]
            b"TS.READ"
                if args.len() >= 3 && args.tail(3).any(|s| s.eq_ignore_ascii_case(b"BLOCK")) =>
            {
                engine::observe::<false, _>(store, args, &mut reply, inner, |out| {
                    let request = crate::commands::timeseries::Read::parse(store, args)?;
                    if !request.render(store, args.at(1), false, out, inner)? {
                        resp::error(
                            out,
                            "-TSDB: blocking TS.READ (with BLOCK) is not allowed inside MULTI, EVAL, or a deny-blocking context",
                        );
                    }
                    Ok(false)
                })
            }
            _ if let Some(sequence) = crate::commands::Sequence::parse(name, args) => {
                engine::observe::<false, _>(store, args, &mut reply, inner, |_| {
                    let (data, size) = replies::Packed::collect(sequence, store, inner)?;
                    direct = size;
                    packed = Some(data);
                    Ok(false)
                })
            }
            _ => engine::execute_observed::<false, _>(
                store,
                args,
                Some(name),
                &mut reply,
                inner,
                |out, read| {
                    if let Some(size) = nested_read_size(out, &read, inner) {
                        direct = size;
                        value = Some(emit_read(read, size));
                    }
                },
            ),
        };
        probe.finish(args, &reply, direct);
        result
    };
    if let Err(error) = result {
        if error
            .get_ref()
            .is_some_and(|cause| cause.is::<crate::pipeline::UndeclaredKey>())
        {
            return Ok(Err("script accessed an undeclared key"));
        }
        if matches!(
            error.kind(),
            io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
        ) {
            reply.clear();
            crate::commands::native_error(&mut reply, &error);
        } else {
            return Err(error);
        }
    } else if reply.is_empty() {
        if let Some(value) = value {
            return Ok(Ok(value));
        }
        if let Some(data) = packed {
            return Ok(Ok(finish(replies::FunctionReply::Packed(data))));
        }
    }
    if search && reply.len() > MAX_FRAME {
        return Ok(Err("command reply exceeds budget"));
    }
    Ok(Ok(finish(replies::FunctionReply::Encoded(reply))))
}

fn nested_read_size(out: &mut Vec<u8>, read: &ReadReply<'_>, inner: RespVersion) -> Option<usize> {
    match read {
        ReadReply::Value { bytes, .. } => Some(bytes.map_or(resp::nil(inner).len(), |v| {
            v.len() + resp::decimal_digits(v.len()) + 5
        })),
        ReadReply::Array(values) if values.len() < MAX_REPLY_NODES => {
            if let Ok(size) = resp::array_size_version(values, inner)
                && size <= MAX_FRAME
            {
                return Some(size);
            }
            resp::error(out, "-ERR script reply exceeds limits");
            None
        }
        _ => {
            resp::error(out, "-ERR script reply exceeds limits");
            None
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/host.rs"]
pub(super) mod tests;
