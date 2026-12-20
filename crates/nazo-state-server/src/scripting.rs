//! Server-side routing and bounded script cache.
mod vm;
use omnilua::{Error, Lua, Value};
pub(crate) use vm::MAX_BYTES;
use vm::{MAX_ARGUMENTS, Script, invalid};

use crate::{
    engine::{self, Engine},
    resp::{self, Args},
    resp_codec::{self, Frame, RespVersion},
    session::Waiters,
};
use sha1::{Digest as _, Sha1};
use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, Mutex},
};

const MAX_CACHE: usize = 128;

#[derive(Default)]
pub(super) struct Cache(Mutex<BTreeMap<[u8; 40], Arc<[u8]>>>);

impl Cache {
    fn put(&self, source: &[u8]) -> io::Result<[u8; 40]> {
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
        } else if sub.eq_ignore_ascii_case(b"FLUSH") && a.len() == 2 {
            self.0
                .lock()
                .map_err(|_| io::Error::other("script cache lock poisoned"))?
                .clear();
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
            |lua, args| {
                if host_error.is_some() {
                    return Err(invalid("script storage error"));
                }
                nested(store, &unique, read_only, lua, args, &mut host_error)
            },
            |value| write_value(&mut reply, version, value, 0, &mut 0),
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
    host_error: &mut Option<io::Error>,
) -> omnilua::Result<Value> {
    let Some((verb, rest)) = argv.split_first() else {
        return Err(invalid("missing script command"));
    };
    let is = |word: &[u8]| verb.eq_ignore_ascii_case(word);
    let read = is(b"GET");
    let supported = (read || is(b"DEL") || is(b"INCR")) && rest.len() == 1
        || (is(b"SET") || is(b"EXPIRE")) && rest.len() == 2;
    if !supported || (!read && read_only) {
        return Err(invalid("command is not allowed in this script"));
    }
    if keys.binary_search(&rest[0].as_slice()).is_err() {
        return Err(invalid("script accessed an undeclared key"));
    }
    let refs: Vec<_> = argv.iter().map(Vec::as_slice).collect();
    let args = Args::Borrowed(&refs);
    if !crate::acl::current_allowed(args) {
        return Err(invalid("ACL denied script command"));
    }
    let mut reply = Vec::new();
    if let Err(error) = engine::execute_version(store, args, &mut reply, RespVersion::Resp2) {
        *host_error = Some(error);
        return Err(invalid("script storage error"));
    }
    let limits = resp_codec::Limits {
        max_frame: MAX_BYTES + 64,
        max_bulk: MAX_BYTES,
        max_items: 1,
    };
    let Some((frame, _)) = resp_codec::decode(&reply, RespVersion::Resp2, limits)
        .map_err(|_| invalid("invalid script command reply"))?
    else {
        return Err(invalid("incomplete script command reply"));
    };
    match frame {
        Frame::Integer(n) => Ok(Value::Integer(n)),
        Frame::Bulk(s) => Ok(Value::String(lua.create_string(s)?)),
        Frame::NullBulk => Ok(Value::Boolean(false)),
        Frame::Simple(s) => {
            let table = lua.create_table()?;
            table.raw_set("ok", lua.create_string(s)?)?;
            Ok(Value::Table(table))
        }
        Frame::Error(s) => Err(invalid(&String::from_utf8_lossy(s))),
        _ => Err(invalid("unsupported script command reply")),
    }
}

fn script_error(out: &mut Vec<u8>, error: &Error) {
    line(out, b"-ERR ", error.to_string().as_bytes());
}

fn line(out: &mut Vec<u8>, prefix: &[u8], bytes: &[u8]) {
    out.extend_from_slice(prefix);
    out.extend(
        bytes
            .iter()
            .take(1024)
            .map(|&b| if matches!(b, b'\r' | b'\n') { b' ' } else { b }),
    );
    out.extend_from_slice(b"\r\n");
}

fn write_value(
    out: &mut Vec<u8>,
    version: RespVersion,
    value: Value,
    depth: usize,
    items: &mut usize,
) -> omnilua::Result<()> {
    *items += 1;
    if depth > 16 || *items > 1024 || out.len() > MAX_BYTES {
        return Err(invalid("script reply exceeds limits"));
    }
    match value {
        Value::Nil | Value::Boolean(false) => {
            if version == RespVersion::Resp3 {
                out.extend_from_slice(b"_\r\n");
            } else {
                resp::bulk(out, None);
            }
        }
        Value::Boolean(true) => resp::int(out, 1),
        Value::Integer(i) => resp::int(out, i),
        Value::Number(n) => resp::int(out, n as i64),
        Value::String(s) => {
            let bytes = s.as_bytes()?;
            if bytes.len().saturating_add(out.len()) > MAX_BYTES {
                return Err(invalid("script reply exceeds byte limit"));
            }
            resp::bulk(out, Some(&bytes));
        }
        Value::Table(t) => {
            if let Value::String(s) = t.raw_get("err")? {
                line(out, b"-", &s.as_bytes()?);
            } else if let Value::String(s) = t.raw_get("ok")? {
                line(out, b"+", &s.as_bytes()?);
            } else {
                let mut values = Vec::new();
                for i in 1..=1025 {
                    let v: Value = t.raw_get(i)?;
                    if matches!(v, Value::Nil) {
                        break;
                    }
                    values.push(v);
                }
                if values.len() > 1024 - *items {
                    return Err(invalid("script reply exceeds item limit"));
                }
                out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', values.len() as i64));
                for v in values {
                    write_value(out, version, v, depth + 1, items)?;
                }
            }
        }
        _ => return Err(invalid("unsupported script return value")),
    }
    Ok(())
}
