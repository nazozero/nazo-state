//! Server-side routing and bounded script cache.
mod function_commands;
mod function_vm;
pub(super) use function_commands::Functions;
pub(crate) use function_vm::validate_catalog;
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
    collections::BTreeMap,
    io,
    sync::{Arc, Mutex, OnceLock, mpsc},
};

const MAX_CACHE: usize = 128;
const MAX_REPLY_FRAME: usize = MAX_BYTES + 64;

type Scripts = BTreeMap<[u8; 40], Arc<[u8]>>;

#[derive(Default)]
pub(super) struct Cache(Mutex<Scripts>);

fn retire_scripts(scripts: Scripts) {
    if scripts.is_empty() {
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
    fn put(&self, source: &[u8]) -> io::Result<[u8; 40]> {
        let digest = digest(source);
        let mut entries = self
            .0
            .lock()
            .map_err(|_| io::Error::other("script cache lock poisoned"))?;
        if !entries.contains_key(&digest) && entries.len() >= MAX_CACHE {
            return Err(io::Error::other("script cache is full"));
        }
        entries.entry(digest).or_insert_with(|| source.into());
        Ok(digest)
    }

    fn get(&self, ascii: &[u8]) -> Option<Arc<[u8]>> {
        let mut id: [u8; 40] = ascii.try_into().ok()?;
        id.make_ascii_lowercase();
        self.0.lock().ok()?.get(&id).cloned()
    }

    fn command(&self, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
        let sub = a.get(1).unwrap_or_default();
        if sub.eq_ignore_ascii_case(b"LOAD") && a.len() == 3 {
            match Script::compile(a.at(2), &[], &[]) {
                Ok(_) => {
                    resp::bulk(out, Some(&self.put(a.at(2))?));
                }
                Err(error) => script_error(out, &error),
            }
        } else if sub.eq_ignore_ascii_case(b"EXISTS") && a.len() > 2 {
            out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', (a.len() - 2) as i64));
            for digest in a.tail(2) {
                resp::int(out, i64::from(self.get(digest).is_some()));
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
            let retired = std::mem::take(
                &mut *self
                    .0
                    .lock()
                    .map_err(|_| io::Error::other("script cache lock poisoned"))?,
            );
            if asynchronous {
                retire_scripts(retired);
            } else {
                drop(retired);
            }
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
) -> io::Result<()> {
    let verb = a.at(0);
    if verb.eq_ignore_ascii_case(b"SCRIPT") {
        return waiters.scripts.command(a, out);
    }
    if waiters.cluster_mode() || crate::replay::replaying() {
        resp::error(
            out,
            "-ERR scripting is not supported in cluster or replay mode",
        );
        return Ok(());
    }
    #[cfg(feature = "replication")]
    if waiters.primary.active() || waiters.follower.active() {
        resp::error(
            out,
            "-ERR scripting is not supported while replication is active",
        );
        return Ok(());
    }
    if [b"FUNCTION".as_slice(), b"FCALL", b"FCALL_RO"]
        .iter()
        .any(|name| verb.eq_ignore_ascii_case(name))
    {
        return function_commands::dispatch(db, database, waiters, version, a, out);
    }
    if a.len() < 3 {
        resp::wrong_arity(out, verb);
        return Ok(());
    }
    let Some(count) = std::str::from_utf8(a.at(2))
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n <= nazo_state::MAX_WRITE_KEYS && n <= a.len() - 3)
    else {
        resp::error(out, "-ERR invalid number of script keys");
        return Ok(());
    };
    if a.len() - 3 > MAX_ARGUMENTS {
        resp::error(out, "-ERR too many script arguments");
        return Ok(());
    }
    let keys: Vec<_> = (3..3 + count).map(|i| a.at(i)).collect();
    let argv: Vec<_> = a.tail(3 + count).collect();
    let cached;
    let by_digest =
        verb.eq_ignore_ascii_case(b"EVALSHA") || verb.eq_ignore_ascii_case(b"EVALSHA_RO");
    let source = if by_digest {
        cached = waiters.scripts.get(a.at(1));
        let Some(s) = cached.as_deref() else {
            resp::error(out, "-NOSCRIPT No matching script. Please use EVAL.");
            return Ok(());
        };
        s
    } else {
        a.at(1)
    };
    let script = match Script::compile(source, &keys, &argv) {
        Ok(script) => script,
        Err(error) => {
            script_error(out, &error);
            return Ok(());
        }
    };
    if !by_digest {
        waiters.scripts.put(source)?;
    }
    let read_only =
        verb.eq_ignore_ascii_case(b"EVAL_RO") || verb.eq_ignore_ascii_case(b"EVALSHA_RO");
    let mut unique = keys;
    unique.sort_unstable();
    unique.dedup();
    let reply = crate::transaction::script_rows(db, database, waiters, &unique, |store| {
        let mut reply = Vec::new();
        let mut host_error = None;
        let result = script.run(
            |lua, args, inner| {
                if host_error.is_some() {
                    return Err(invalid("script storage error"));
                }
                nested(store, &unique, read_only, lua, args, inner, &mut host_error)
            },
            |value, inner| replies::write(&mut reply, version, inner, value),
        );
        if let Some(error) = host_error {
            return Err(error);
        }
        if let Err(error) = result {
            reply.clear();
            script_error(&mut reply, &error);
        }
        Ok(reply)
    })?;
    out.extend_from_slice(&reply);
    Ok(())
}

fn nested(
    store: &impl Engine,
    keys: &[&[u8]],
    read_only: bool,
    lua: &Lua,
    argv: &[Vec<u8>],
    inner: RespVersion,
    host_error: &mut Option<io::Error>,
) -> omnilua::Result<Value> {
    let result = match execute_nested(store, keys, read_only, argv, inner) {
        Ok(result) => result,
        Err(error) => {
            *host_error = Some(error);
            return Err(invalid("script storage error"));
        }
    };
    nested_reply(lua, &result.map_err(invalid)?, inner)
}

fn execute_nested(
    store: &impl Engine,
    keys: &[&[u8]],
    read_only: bool,
    argv: &[Vec<u8>],
    inner: RespVersion,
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
    ]
    .into_iter()
    .any(is);
    let (read, key_count) = if one_key_read && rest.len() == 1 {
        (true, 1)
    } else if (is(b"EXISTS") || is(b"MGET")) && !rest.is_empty() {
        (true, rest.len())
    } else if is(b"DEL") && !rest.is_empty() {
        (false, rest.len())
    } else if (is(b"INCR") && rest.len() == 1)
        || (is(b"SET") && rest.len() >= 2)
        || (is(b"EXPIRE") && rest.len() == 2)
    {
        (false, 1)
    } else {
        return Ok(Err("command is not allowed in this script"));
    };
    if !read && read_only {
        return Ok(Err("command is not allowed in this script"));
    }
    if rest[..key_count]
        .iter()
        .any(|key| keys.binary_search(&key.as_slice()).is_err())
    {
        return Ok(Err("script accessed an undeclared key"));
    }
    let refs: Vec<_> = argv.iter().map(Vec::as_slice).collect();
    let args = Args::Borrowed(&refs);
    if !crate::acl::current_allowed(args) {
        return Ok(Err("ACL denied script command"));
    }
    let mut reply = Vec::new();
    if let Err(error) = engine::execute_version_with(store, args, &mut reply, inner, |out, read| {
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
    }) {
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
    match frame {
        Frame::Integer(n) => Ok(Value::Integer(n)),
        Frame::Bulk(s) => Ok(Value::String(lua.create_string(s)?)),
        Frame::NullBulk | Frame::NullArray | Frame::Null => Ok(nested_null(inner)),
        Frame::Array(items) => {
            let table = lua.create_table()?;
            for (offset, item) in items.into_iter().enumerate() {
                let item = match item {
                    Frame::Bulk(s) => Value::String(lua.create_string(s)?),
                    Frame::NullBulk | Frame::Null => nested_null(inner),
                    _ => return Err(invalid("unsupported script command array item")),
                };
                table.raw_set(offset + 1, item)?;
            }
            Ok(Value::Table(table))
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
