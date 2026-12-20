//! Standalone Memory function command admission and canonical source catalog.
use crate::engine::Engine;
use crate::rdb::function_payload as codec;
use crate::resp::{self, Args};
use crate::resp_codec::RespVersion;
use crate::session::Waiters;
use nazo_state::{Change, TransactionEdit};
use std::io;
use std::sync::{Arc, Mutex};

use super::{execute_nested, function_vm::Worker, replies, vm};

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

pub(super) fn dispatch(
    db: &impl Engine,
    database: u64,
    waiters: &Waiters,
    version: RespVersion,
    a: Args<'_>,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    // Write/Sync, topology changes and replay need their own publication qualification.
    if db.native_durable() || !db.atomic_commands() {
        resp::error(out, "-ERR Lua functions require standalone Memory");
        return Ok(());
    }
    if a.at(0).eq_ignore_ascii_case(b"FUNCTION") {
        let sub = a.get(1).unwrap_or_default();
        if sub.eq_ignore_ascii_case(b"DUMP") && a.len() == 2 {
            let data = match catalog(db)? {
                Some(data) => data,
                None => codec::encode(&[], codec::MAX_LIBRARIES, codec::MAX_BYTES)?,
            };
            resp::bulk(out, Some(&data));
            return Ok(());
        }
        let replace = a.len() == 4 && a.at(2).eq_ignore_ascii_case(b"REPLACE");
        if !sub.eq_ignore_ascii_case(b"LOAD") || !(a.len() == 3 || replace) {
            resp::error(
                out,
                "-ERR invalid or unsupported FUNCTION subcommand or arguments",
            );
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
            |args, inner| execute_nested(rows, &keys, false, args, inner),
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
