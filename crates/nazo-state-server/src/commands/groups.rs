//! Translate stream group requests and encode replies before mutating group state.
use super::{Aggregate, Args, RespVersion, bulk, int, integer, invalid};
use crate::resp::{self, OK};
use nazo_state::native::{Native, NativeBackend, PendingRange, StreamClaim, StreamDelivery};
use std::io;

pub(super) fn execute<B: NativeBackend>(
    db: &Native<B>,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
) -> io::Result<()> {
    let n = a.len();
    let option = |at, name: &[u8]| a.get(at).is_some_and(|arg| arg.eq_ignore_ascii_case(name));
    let syntax = || invalid("ERR syntax error");
    match verb {
        b"XGROUP" if option(1, b"CREATE") && (n == 5 || n == 6 && option(5, b"MKSTREAM")) => {
            db.xgroup_create(a.at(2), a.at(3), a.at(4), n == 6)?;
            out.extend_from_slice(OK);
        }
        b"XGROUP" if option(1, b"DESTROY") && n == 4 => {
            int(out, i64::from(db.xgroup_destroy(a.at(2), a.at(3))?));
        }
        b"XGROUP" if n == 5 && (option(1, b"CREATECONSUMER") || option(1, b"DELCONSUMER")) => {
            int(
                out,
                db.xgroup_consumer(a.at(2), a.at(3), a.at(4), option(1, b"DELCONSUMER"))? as i64,
            );
        }
        b"XACK" if n >= 4 => {
            let ids: Vec<_> = a.tail(3).collect();
            int(out, db.xack(a.at(1), a.at(2), &ids)? as i64);
        }
        b"XPENDING" if n == 3 => {
            let pending = db.xpending(a.at(1), a.at(2))?;
            out.extend_from_slice(b"*4\r\n");
            int(out, pending.count as i64);
            for id in [pending.first, pending.last] {
                if let Some(id) = id {
                    bulk(out, Some(&id));
                } else {
                    out.extend_from_slice(resp::nil(v));
                }
            }
            if pending.count == 0 {
                out.extend_from_slice(if v == RespVersion::Resp3 {
                    b"_\r\n"
                } else {
                    b"*-1\r\n"
                });
            } else {
                let mut reply = Aggregate::new(out, b'*');
                let n = pending.consumers.len();
                for (name, count) in pending.consumers {
                    reply.header(2)?;
                    reply.bytes(&name)?;
                    reply.bytes(count.to_string().as_bytes())?;
                }
                reply.finish(n)?;
            }
        }
        b"XPENDING" if n >= 6 => {
            let mut offset = 3;
            let idle = if option(offset, b"IDLE") {
                let idle = integer::<i64>(a.get(offset + 1).ok_or_else(syntax)?)?.max(0) as u64;
                offset += 2;
                idle
            } else {
                0
            };
            if !(n == offset + 3 || n == offset + 4) {
                return Err(syntax());
            }
            let rows = db.xpending_range(
                a.at(1),
                a.at(2),
                PendingRange {
                    start: a.at(offset),
                    end: a.at(offset + 1),
                    count: integer::<i64>(a.at(offset + 2))?.max(0) as usize,
                    consumer: a.get(offset + 3),
                    min_idle_ms: idle,
                },
            )?;
            let mut reply = Aggregate::new(out, b'*');
            let n = rows.len();
            for row in rows {
                reply.header(4)?;
                reply.bytes(&row.id)?;
                reply.bytes(&row.consumer)?;
                int(reply.out, row.idle_ms.min(i64::MAX as u64) as i64);
                int(reply.out, row.deliveries.min(i64::MAX as u64) as i64);
            }
            reply.finish(n)?;
        }
        b"XCLAIM" if n >= 6 => {
            let just_id = option(n - 1, b"JUSTID");
            let ids: Vec<_> = a.tail(5).take(n - 5 - usize::from(just_id)).collect();
            let mut reply = Aggregate::new(out, b'*');
            let n = db.visit_xclaim(
                a.at(1),
                StreamClaim {
                    group: a.at(2),
                    consumer: a.at(3),
                    min_idle_ms: integer::<i64>(a.at(4))?.max(0) as u64,
                    ids: &ids,
                    just_id,
                },
                |id, fields| {
                    if just_id {
                        reply.bytes(id)?;
                    } else {
                        reply.stream_entry(id, fields)?;
                    }
                    // The final array count can grow by two decimal digits.
                    reply.room(2)
                },
            )?;
            reply.finish(n)?;
        }
        b"XREADGROUP" if n >= 7 && option(1, b"GROUP") => {
            let mut i = 4;
            let mut count = 0;
            let mut no_ack = false;
            while i < n {
                if option(i, b"STREAMS") {
                    break;
                }
                if option(i, b"NOACK") {
                    no_ack = true;
                    i += 1;
                } else if option(i, b"COUNT") {
                    count = integer(a.get(i + 1).ok_or_else(syntax)?)?;
                    i += 2;
                } else {
                    return Err(syntax());
                }
            }
            if n != i + 3 {
                return Err(invalid("ERR only one stream per XREADGROUP is supported"));
            }
            let key = a.at(i + 1);
            let after = a.at(i + 2);
            let resp3 = v == RespVersion::Resp3;
            let mut reply = Aggregate::new(out, if resp3 { b'%' } else { b'*' });
            if !resp3 {
                reply.header(2)?;
            }
            reply.bytes(key)?;
            let at = reply.out.len();
            reply.header(0)?;
            let delivered = db.visit_xreadgroup(
                key,
                StreamDelivery {
                    group: a.at(2),
                    consumer: a.at(3),
                    after,
                    count,
                    no_ack,
                },
                |id, fields| {
                    if let Some(fields) = fields {
                        reply.stream_entry(id, fields)?;
                    } else {
                        reply.header(2)?;
                        reply.bytes(id)?;
                        let nil = if resp3 {
                            b"_\r\n".as_slice()
                        } else {
                            b"*-1\r\n"
                        };
                        reply.room(nil.len())?;
                        reply.out.extend_from_slice(nil);
                    }
                    // Check before publishing the delivery and its PEL edit.
                    reply.room(2)
                },
            )?;
            if delivered == 0 && after == b">" {
                reply.out.truncate(reply.start);
                reply
                    .out
                    .extend_from_slice(if resp3 { b"_\r\n" } else { b"*-1\r\n" });
            } else {
                reply.finish_at(at, delivered)?;
                reply.finish(1)?;
            }
        }
        _ => return Err(syntax()),
    }
    Ok(())
}
