//! Dispatch a decoded command and record its reply boundary for observation.

use super::{
    Args, Engine, FastCmd, NIL, OK, ReadReply, RespVersion, SetOptions, UNIX_EPOCH, WRONGTYPE,
    bulk, clock, conditional, counter, decode_string, encode_string, error, exists, expire,
    expiry_error, fast_cmd, getex, int, io, is, multi_set, number, set_options, store,
    with_read_keys,
};

mod wide;

/// Returns true to close the connection once this reply is sent.
#[cfg(test)]
pub fn execute(db: &impl Engine, args: Args<'_>, out: &mut Vec<u8>) -> io::Result<bool> {
    execute_version(db, args, out, RespVersion::Resp2)
}

pub fn execute_version(
    db: &impl Engine,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
) -> io::Result<bool> {
    let _command_clock = crate::command_clock::ensure();
    let observation = crate::diagnostics::Probe::start(args);
    let start = out.len();
    let mut scratch = [0; 32];
    let word = command_word(args.at(0), &mut scratch);
    let result = execute_observed::<true, _>(db, args, word, out, version, |out, reply| {
        reply.append(out, version)
    });
    observation.finish(args, out.get(start..).unwrap_or_default(), 0);
    result
}

/// Borrow canonical command words. Only mixed/lowercase verbs need scratch space.
/// Keep the input untouched for diagnostics, transaction replay and errors.
#[inline]
pub(crate) fn command_word<'a>(verb: &'a [u8], scratch: &'a mut [u8; 32]) -> Option<&'a [u8]> {
    let dst = scratch.get_mut(..verb.len())?;
    if !verb.iter().any(u8::is_ascii_lowercase) {
        return Some(verb);
    }
    dst.copy_from_slice(verb);
    dst.make_ascii_uppercase();
    Some(dst)
}

/// The session owns its observation. Nested callers use execute_version
/// to start a distinct observation for each child command.
pub(crate) fn execute_observed<const CAPTURE: bool, E: Engine>(
    db: &E,
    args: Args<'_>,
    word: Option<&[u8]>,
    out: &mut Vec<u8>,
    version: RespVersion,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<bool> {
    observe::<CAPTURE, _>(db, args, out, version, |out| match word {
        Some(name) => match fast_cmd(name) {
            Some(cmd) => execute_core(db, cmd, args, out, version, |out, reply, _| {
                emit(out, reply);
                0
            })
            .map(|_| false),
            None => execute_extended(db, args, name, out, version, emit),
        },
        None => {
            crate::resp::unknown_command(out, args);
            Ok(false)
        }
    })
}

#[inline]
pub(crate) fn observe<const CAPTURE: bool, E: Engine>(
    db: &E,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
    run: impl FnOnce(&mut Vec<u8>) -> io::Result<bool>,
) -> io::Result<bool> {
    crate::diagnostics::Probe::set_location(db.replication_database());
    #[cfg(feature = "replication")]
    let effects = if CAPTURE {
        crate::replication::effects::Command::capture(db, db.replication_database(), args)
    } else {
        None
    };
    let read = crate::client::tracking::read(args, db.is_staged());
    let start = out.len();
    let result = run(out);
    #[cfg(not(feature = "search"))]
    let result = crate::indexing::reply(result, out, start, false);
    read.finish(result.is_ok());
    #[cfg(feature = "replication")]
    if result.is_ok() {
        let id = db.replication_database();
        if let Some(effects) = effects {
            effects.finish(db, id, args, out.get(start..).unwrap_or_default());
        }
    }
    if version == RespVersion::Resp3 && out.get(start..) == Some(NIL) {
        out.truncate(start);
        out.extend_from_slice(b"_\r\n");
    }
    result
}

/// Single authoritative execution for extended (non-core) `Route::Native` commands
/// invoked through the unified Embedded/TCP pipeline.
#[inline(never)]
pub(crate) fn execute_native_unified<E: Engine>(
    db: &E,
    name: &[u8],
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
    emit: &mut dyn FnMut(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<()> {
    let start = out.len();
    let result = execute_extended(db, args, name, out, version, |out, reply| emit(out, reply));
    #[cfg(not(feature = "search"))]
    let result = crate::indexing::reply(result, out, start, false);
    if version == RespVersion::Resp3 && out.get(start..) == Some(NIL) {
        out.truncate(start);
        out.extend_from_slice(b"_\r\n");
    }
    result.map(|_| ())
}

// Both callers have already ruled out core commands. Keep a single
// implementation for the remaining verbs, including their arity errors.
fn execute_extended<E: Engine>(
    db: &E,
    args: Args<'_>,
    name: &[u8],
    out: &mut Vec<u8>,
    version: RespVersion,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<bool> {
    let verb = args.at(0);
    let n = args.len();
    let exact = |size| n == size;
    let unary = || args.at(1);
    match name {
        b"LOLWUT" => {
            crate::lolwut::run(args, version, out);
            return Ok(false);
        }
        b"MONITOR" => {
            if !exact(1) {
                crate::resp::wrong_arity(out, b"monitor");
            } else {
                error(out, "-ERR MONITOR isn't allowed for DENY BLOCKING client");
            }
            return Ok(false);
        }
        b"DBSIZE" => {
            if !exact(1) {
                crate::resp::wrong_arity(out, verb);
                return Ok(false);
            }
            let mut n = 0_i64;
            db.visit_live_rows(&mut |_, _| {
                n += 1;
                Ok(())
            })?;
            crate::resp::int(out, n);
            return Ok(false);
        }
        b"PUBLISH" | b"SPUBLISH" | b"PUBSUB" => {
            crate::pubsub::command(db, args, out, crate::resp::int)?;
            return Ok(false);
        }
        b"RENAME" | b"RENAMENX" | b"COPY" | b"MOVE" => {
            if !crate::transfer::valid_arity(args) {
                crate::resp::wrong_arity(out, verb);
                return Ok(false);
            }
            if !db.atomic_commands() {
                error(
                    out,
                    "-ERR atomic commands unavailable in this persistence mode",
                );
                return Ok(false);
            }
            let op = match crate::transfer::Transfer::parse(
                args,
                db.replication_database(),
                crate::database::DatabaseLimit::current(),
                db.cluster_mode(),
            ) {
                Ok(op) => op,
                Err(e) => {
                    error(out, e);
                    return Ok(false);
                }
            };
            let (outcome, _) = db.transfer(&op)?;
            outcome.append(out);
            return Ok(false);
        }
        b"DIGEST" => {
            if exact(2) {
                conditional::digest(db, unary(), out)?;
                return Ok(false);
            }
        }
        b"DELEX" => {
            conditional::delete(db, args, out)?;
            return Ok(false);
        }
        b"TOUCH" => {
            if exact(2) {
                out.extend_from_slice(if db.contains_key(unary())? {
                    b":1\r\n"
                } else {
                    b":0\r\n"
                });
                return Ok(false);
            }
            if n >= 2 {
                if n - 1 > nazo_state::MAX_READ_KEYS {
                    wide::read(db, args, out, false, emit)?;
                } else {
                    int(out, exists(db, args)?);
                }
                return Ok(false);
            }
        }
        b"TIME" => {
            if exact(1) {
                let (wall, _) = clock()
                    .sample_at(db.command_time())
                    .ok_or_else(|| io::Error::other("invalid server time"))?;
                let t = wall.duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
                out.extend_from_slice(b"*2\r\n");
                bulk(out, Some(t.as_secs().to_string().as_bytes()));
                bulk(out, Some(t.subsec_micros().to_string().as_bytes()));
                return Ok(false);
            }
        }
        b"EXPIRETIME" | b"PEXPIRETIME" => {
            if exact(2) {
                let stamp = db.expiration(unary())?;
                let value = match stamp {
                    None => -2,
                    Some(None) => -1,
                    Some(Some(at)) => {
                        let ms = clock()
                            .sample_at(at)
                            .and_then(|(wall, _)| wall.duration_since(UNIX_EPOCH).ok())
                            .ok_or_else(|| io::Error::other("deadline outside epoch milliseconds"))?
                            .as_millis();
                        i64::try_from(if name == b"EXPIRETIME" {
                            (ms + 500) / 1000
                        } else {
                            ms
                        })
                        .map_err(io::Error::other)?
                    }
                };
                int(out, value);
                return Ok(false);
            }
        }
        b"GETSET" => {
            if exact(3) {
                let options = SetOptions {
                    get: true,
                    ..SetOptions::default()
                };
                store(db, out, unary(), args.at(2), options)?;
                return Ok(false);
            }
        }
        b"SCAN" => {
            crate::commands::scan::run(db, args, out)?;
            return Ok(false);
        }
        b"MULTI" | b"WATCH" | b"UNWATCH" => {
            // Unsupported transaction entry must not reinterpret already-pipelined
            // transaction commands as independent writes. No transaction is started.
            error(
                out,
                "-ERR transactions are not supported; closing connection",
            );
            return Ok(true);
        }
        b"CLIENT" => {
            if exact(4)
                && is(unary(), b"SETINFO")
                && (is(args.at(2), b"LIB-NAME") || is(args.at(2), b"LIB-VER"))
            {
                out.extend_from_slice(OK);
            } else {
                error(out, "-ERR unsupported CLIENT subcommand");
            }
            return Ok(false);
        }
        b"MSETEX" | b"MSETNX" => {
            multi_set::execute(db, args, out)?;
            return Ok(false);
        }
        b"QUIT" => {
            out.extend_from_slice(OK);
            return Ok(true);
        }
        b"NZSYNC" | b"NZCHECKPOINT" => {
            if exact(1) {
                let enabled = if name == b"NZSYNC" {
                    db.barrier()?
                } else {
                    db.checkpoint()?
                };
                if enabled {
                    out.extend_from_slice(b"+OK\r\n");
                } else {
                    error(out, "-ERR persistence is disabled");
                }
                return Ok(false);
            }
        }
        b"DUMP" | b"RESTORE" | b"RESTORE-ASKING" => {
            if !crate::rdb::command(db, args, out)? {
                crate::resp::unknown_command(out, args);
            }
            return Ok(false);
        }
        b"SLOWLOG" | b"LATENCY" | b"HOTKEYS" => {
            if !crate::diagnostics::command(args, version, out) {
                crate::resp::unknown_command(out, args);
            }
            return Ok(false);
        }
        b"OBJECT" | b"MEMORY" => {
            if !crate::memory_controls::command(db, args, version, out)? {
                crate::resp::unknown_command(out, args);
            }
            return Ok(false);
        }
        b"BLPOP" | b"BRPOP" | b"LMPOP" | b"BLMPOP" | b"LMOVE" | b"BLMOVE" | b"LMOVEM"
        | b"BLMOVEM" | b"RPOPLPUSH" | b"BRPOPLPUSH" | b"BZPOPMIN" | b"BZPOPMAX" | b"BZMPOP"
        | b"BZMOVE" => {
            if !crate::blocking_list::execute_immediate(db, args, version, out)? {
                crate::resp::unknown_command(out, args);
            }
            return Ok(false);
        }
        _ => {
            if !crate::commands::execute(db, name, args, out, version)? {
                crate::resp::unknown_command(out, args);
            }
            return Ok(false);
        }
    }
    crate::resp::wrong_arity(out, verb);
    Ok(false)
}

/// Single authoritative execution for all 25 core commands, shared across
/// Embedded, TCP, and the slow path (`execute_inner`).
/// Returns direct-sent reply bytes (`0` when all reply bytes are buffered in `out`).
#[inline(always)]
fn execute_core<E: Engine>(
    db: &E,
    cmd: FastCmd,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>, RespVersion) -> usize,
) -> io::Result<usize> {
    let n = args.len();
    match cmd {
        FastCmd::Ping if n == 1 => {
            out.extend_from_slice(b"+PONG\r\n");
            Ok(0)
        }
        FastCmd::Get if n == 2 => db.get(args.at(1), |value| {
            match value.map(decode_string).transpose() {
                Ok(Some(bytes)) => emit(
                    out,
                    ReadReply::Value {
                        bytes: Some(bytes),
                        detached: false,
                    },
                    version,
                ),
                Ok(None) => {
                    out.extend_from_slice(crate::resp::nil(version));
                    0
                }
                Err(_) => {
                    error(out, WRONGTYPE);
                    0
                }
            }
        }),
        FastCmd::Set if n == 3 => {
            db.put(args.at(1), &encode_string(args.at(2)), None)?;
            out.extend_from_slice(OK);
            Ok(0)
        }
        FastCmd::Mget if n >= 2 && n - 1 <= nazo_state::MAX_READ_KEYS => {
            with_read_keys(args, |keys| {
                db.read_many_dyn(keys, |rows| {
                    if rows.iter().flatten().all(|v| match decode_string(v) {
                        Ok(s) => s.len() == v.len(),
                        Err(_) => false,
                    }) {
                        return emit(out, ReadReply::Array(rows), version);
                    }
                    let mut decoded = [None; nazo_state::MAX_READ_KEYS];
                    for (slot, row) in decoded.iter_mut().zip(rows) {
                        *slot = row.and_then(|s| decode_string(s).ok());
                    }
                    emit(out, ReadReply::Array(&decoded[..rows.len()]), version)
                })
            })
        }
        FastCmd::Exists if n >= 2 && n - 1 <= nazo_state::MAX_READ_KEYS => {
            let _peek = nazo_state::AccessNoTouch::enter();
            if n == 2 {
                out.extend_from_slice(if db.contains_key(args.at(1))? {
                    b":1\r\n"
                } else {
                    b":0\r\n"
                });
            } else {
                int(out, exists(db, args)?);
            }
            Ok(0)
        }
        FastCmd::Del if n == 2 => {
            int(out, i64::from(db.delete(args.at(1))?));
            Ok(0)
        }
        _ => {
            let mut emit_once = Some(emit);
            let mut direct = 0;
            let mut dyn_emit = |out: &mut Vec<u8>, reply: ReadReply<'_>| {
                if let Some(f) = emit_once.take() {
                    direct = f(out, reply, version);
                }
            };
            execute_core_extended(db, cmd, args, out, version, &mut dyn_emit)?;
            Ok(direct)
        }
    }
}

/// Pipeline-safe core execution wrapper for unified Embedded and TCP callers.
/// Handles opaque-search catalog errors (when `search` feature is off);
/// RESP3 null normalization is handled inline in `execute_core` and `execute_core_extended`.
#[inline(always)]
pub(crate) fn execute_core_reply<E: Engine>(
    db: &E,
    cmd: FastCmd,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>, RespVersion) -> usize,
) -> io::Result<usize> {
    #[cfg(not(feature = "search"))]
    let start = out.len();
    let result = execute_core(db, cmd, args, out, version, emit);
    #[cfg(not(feature = "search"))]
    let result = crate::indexing::reply(result, out, start, 0);
    result
}

#[inline(never)]
fn execute_core_extended<E: Engine>(
    db: &E,
    cmd: FastCmd,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
    emit: &mut dyn FnMut(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<()> {
    let start = out.len();
    execute_core_extended_inner(db, cmd, args, out, emit)?;
    if version == RespVersion::Resp3 && out.get(start..) == Some(NIL) {
        out.truncate(start);
        out.extend_from_slice(b"_\r\n");
    }
    Ok(())
}

#[inline(always)]
fn execute_core_extended_inner<E: Engine>(
    db: &E,
    cmd: FastCmd,
    args: Args<'_>,
    out: &mut Vec<u8>,
    emit: &mut dyn FnMut(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<()> {
    let n = args.len();
    match cmd {
        FastCmd::Ping => {
            match n {
                1 => out.extend_from_slice(b"+PONG\r\n"),
                2 => {
                    bulk(out, Some(args.at(1)));
                }
                _ => crate::resp::wrong_arity(out, args.at(0)),
            }
            return Ok(());
        }
        FastCmd::Get => {}
        FastCmd::Set => {
            if n > 3 {
                match set_options(db, args) {
                    Ok(opt) => store(db, out, args.at(1), args.at(2), opt)?,
                    Err(msg) => expiry_error(out, msg, args.at(0)),
                }
                return Ok(());
            }
        }
        FastCmd::Mget => {
            if n >= 2 {
                wide::read(db, args, out, true, emit)?;
                return Ok(());
            }
        }
        FastCmd::Exists => {
            if n >= 2 {
                let _peek = nazo_state::AccessNoTouch::enter();
                wide::read(db, args, out, false, emit)?;
                return Ok(());
            }
        }
        FastCmd::Del | FastCmd::Unlink => {
            if n == 2 {
                int(out, i64::from(db.delete(args.at(1))?));
                return Ok(());
            }
            if n > 2 {
                if n - 1 > nazo_state::MAX_WRITE_KEYS
                    && !(db.is_staged() && db.set_backend().is_some())
                {
                    wide::remove(db, args, out)?;
                    return Ok(());
                }
                let count = db.remove_many(args.tail(1))?;
                int(out, count as i64);
                return Ok(());
            }
        }
        FastCmd::Getdel => {
            if n == 2 {
                db.getdel(args.at(1), out, |out, value| {
                    emit(
                        out,
                        ReadReply::Value {
                            bytes: value,
                            detached: true,
                        },
                    )
                })?;
                return Ok(());
            }
        }
        FastCmd::Incr | FastCmd::Decr | FastCmd::Incrby | FastCmd::Decrby => {
            let by = matches!(cmd, FastCmd::Incrby | FastCmd::Decrby);
            let subtract = matches!(cmd, FastCmd::Decr | FastCmd::Decrby);
            if n == if by { 3 } else { 2 } {
                match if by { number(args.at(2)) } else { Ok(1) } {
                    Ok(i64::MIN) if cmd == FastCmd::Decrby => {
                        error(out, "-ERR decrement would overflow")
                    }
                    Ok(delta) => counter(db, out, args.at(1), delta, subtract)?,
                    Err(msg) => error(out, msg),
                }
                return Ok(());
            }
        }
        FastCmd::Setex | FastCmd::Psetex => {
            if n == 4 {
                let unit = if cmd == FastCmd::Setex { b"EX" } else { b"PX" };
                let mut options = SetOptions::default();
                match options.set_deadline(db.command_time(), unit, args.at(2)) {
                    Ok(()) => store(db, out, args.at(1), args.at(3), options)?,
                    Err(msg) => expiry_error(out, msg, args.at(0)),
                }
                return Ok(());
            }
        }
        FastCmd::Getex => {
            if n >= 2 {
                getex(db, args, out)?;
                return Ok(());
            }
        }
        FastCmd::Expire | FastCmd::Pexpire | FastCmd::Expireat | FastCmd::Pexpireat => {
            if n >= 3 {
                let unit: &[u8] = match cmd {
                    FastCmd::Expire => b"EX",
                    FastCmd::Pexpire => b"PX",
                    FastCmd::Expireat => b"EXAT",
                    _ => b"PXAT",
                };
                expire(db, args, out, unit)?;
                return Ok(());
            }
        }
        FastCmd::Ttl | FastCmd::Pttl => {
            if n == 2 {
                let now = db.command_time();
                let result = match db.expiration(args.at(1))? {
                    None => -2,
                    Some(None) => -1,
                    Some(Some(deadline)) => {
                        let epoch_ms = |instant| {
                            clock()
                                .sample_at(instant)
                                .and_then(|(wall, _)| wall.duration_since(UNIX_EPOCH).ok())
                                .map(|d| d.as_millis())
                                .ok_or_else(|| io::Error::other("invalid expiry clock"))
                        };
                        let ms = epoch_ms(deadline)?.saturating_sub(epoch_ms(now)?);
                        let units = if cmd == FastCmd::Ttl {
                            (ms + 500) / 1000
                        } else {
                            ms
                        };
                        let Ok(value) = i64::try_from(units) else {
                            error(out, "-ERR TTL exceeds protocol integer range");
                            return Ok(());
                        };
                        value
                    }
                };
                int(out, result);
                return Ok(());
            }
        }
        FastCmd::Persist => {
            if n == 2 {
                int(
                    out,
                    i64::from(db.expire_if(args.at(1), None, |old| old.is_some())?),
                );
                return Ok(());
            }
        }
        FastCmd::Mset => {
            if n >= 3 && !n.is_multiple_of(2) {
                if n / 2 > nazo_state::MAX_WRITE_KEYS / 2 {
                    wide::set(db, args, out)?;
                    return Ok(());
                }
                let native = nazo_state::native::Native::new(crate::commands::Adapter(db));
                let pair = |i: usize| (args.at(1 + i * 2), args.at(2 + i * 2));
                if n == 5 {
                    native.mset(&[pair(0), pair(1)])?;
                } else {
                    let mut pairs = [(&[][..], &[][..]); nazo_state::MAX_WRITE_KEYS / 2];
                    let pairs = &mut pairs[..n / 2];
                    for (i, slot) in pairs.iter_mut().enumerate() {
                        *slot = pair(i);
                    }
                    native.mset(pairs)?;
                }
                out.extend_from_slice(OK);
                return Ok(());
            }
        }
        FastCmd::Strlen => {
            if n == 2 {
                db.get(args.at(1), |value| {
                    match value.map(decode_string).transpose() {
                        Ok(v) => int(out, v.map_or(0, |v| v.len() as i64)),
                        Err(_) => error(out, WRONGTYPE),
                    }
                })?;
                return Ok(());
            }
        }
        FastCmd::Echo => {
            if n == 2 {
                bulk(out, Some(args.at(1)));
                return Ok(());
            }
        }
    }
    crate::resp::wrong_arity(out, args.at(0));
    Ok(())
}
