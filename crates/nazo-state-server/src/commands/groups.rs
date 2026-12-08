//! Translate stream group requests and encode replies before mutating group state.
use super::{Adapter, Aggregate, Args, RespVersion, bulk, int, integer, invalid};
use crate::{
    engine::Engine,
    pipeline::Staged,
    resp::{self, OK},
    transaction::AtomicRows,
};
use nazo_state::native::{Native, NativeBackend, PendingRange, StreamClaim, StreamDelivery};
use std::{io, time::Instant};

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
        _ => return Err(syntax()),
    }
    Ok(())
}

const MAX_READ_STREAMS: usize = 16;

struct Read<'a> {
    args: Args<'a>,
    keys_at: usize,
    streams: usize,
    count: usize,
    no_ack: bool,
}

impl<'a> Read<'a> {
    fn parse(args: Args<'a>) -> io::Result<Self> {
        let n = args.len();
        let is = |at, name: &[u8]| {
            args.get(at)
                .is_some_and(|arg| arg.eq_ignore_ascii_case(name))
        };
        let syntax = || invalid("ERR syntax error");
        if n < 7 || !is(1, b"GROUP") {
            return Err(syntax());
        }
        let mut i = 4;
        let mut count = 0;
        let mut no_ack = false;
        while i < n && !is(i, b"STREAMS") {
            if is(i, b"NOACK") {
                no_ack = true;
                i += 1;
            } else if is(i, b"COUNT") {
                let n = integer::<i64>(args.get(i + 1).ok_or_else(syntax)?)?.max(0);
                count = usize::try_from(n).unwrap_or(usize::MAX);
                i += 2;
            } else {
                return Err(syntax());
            }
        }
        let args_after_marker = n.saturating_sub(i + 1);
        if args_after_marker < 2 || !args_after_marker.is_multiple_of(2) {
            return Err(syntax());
        }
        let streams = args_after_marker / 2;
        if streams > MAX_READ_STREAMS {
            return Err(invalid("ERR too many streams"));
        }
        Ok(Self {
            args,
            keys_at: i + 1,
            streams,
            count,
            no_ack,
        })
    }

    fn keys(&self) -> impl ExactSizeIterator<Item = &'a [u8]> {
        self.args.tail(self.keys_at).take(self.streams)
    }

    fn render<B: NativeBackend>(
        &self,
        db: &Native<B>,
        out: &mut Vec<u8>,
        v: RespVersion,
    ) -> io::Result<()> {
        let resp3 = v == RespVersion::Resp3;
        let mut n = 0;
        let mut reply = Aggregate::new(out, if resp3 { b'%' } else { b'*' });
        for (key, after) in self.keys().zip(self.args.tail(self.keys_at + self.streams)) {
            let at = reply.out.len();
            if !resp3 {
                reply.header(2)?;
            }
            reply.bytes(key)?;
            let entries_at = reply.out.len();
            reply.header(0)?;
            let delivered = db.visit_xreadgroup(
                key,
                StreamDelivery {
                    group: self.args.at(2),
                    consumer: self.args.at(3),
                    after,
                    count: self.count,
                    no_ack: self.no_ack,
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
                    // Reserve growth of this stream's length (up to 256)
                    // and the outer length (up to 16) before publishing.
                    reply.room(3)
                },
            )?;
            if delivered == 0 && after == b">" {
                reply.out.truncate(at);
            } else {
                reply.finish_at(entries_at, delivered)?;
                n += 1;
            }
        }
        if n == 0 {
            reply.out.truncate(reply.start);
            reply
                .out
                .extend_from_slice(if resp3 { b"_\r\n" } else { b"*-1\r\n" });
        } else {
            reply.finish(n)?;
        }
        Ok(())
    }
}

pub(super) fn read<E: Engine>(
    db: &E,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
) -> io::Result<()> {
    let request = Read::parse(args)?;
    if request.streams == 1 {
        return request.render(&Native::new(Adapter(db)), out, version);
    }
    if !E::ATOMIC_COMMANDS {
        return Err(invalid("ERR multiple streams not supported in this mode"));
    }
    // Declare each key once for the store, but serve occurrences in client
    // order. A repeated key observes the preceding staged delivery.
    let mut keys: Vec<_> = request.keys().collect();
    keys.sort_unstable();
    keys.dedup();
    db.commit_commands(&keys, |entries| {
        let mut rows = AtomicRows::new(entries, Instant::now());
        let store = Staged::new(&keys, &mut rows);
        request.render(&Native::new(Adapter(&store)), out, version)?;
        Ok((rows.changes, ()))
    })
}
