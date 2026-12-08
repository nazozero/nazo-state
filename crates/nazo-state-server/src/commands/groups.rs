//! Translate stream group requests and encode replies before mutating group state.
use super::{Adapter, Aggregate, Args, RespVersion, bulk, int, integer, invalid};
use crate::{
    engine::Engine,
    pipeline::Staged,
    resp::{self, OK},
    transaction::AtomicRows,
};
use nazo_state::native::{
    Native, NativeBackend, PendingRange, StreamAutoClaim, StreamClaim, StreamDelivery,
};
use std::{io, time::Instant};

pub(super) fn execute(
    engine: &impl Engine,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
) -> io::Result<()> {
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let option = |at, name: &[u8]| a.get(at).is_some_and(|arg| arg.eq_ignore_ascii_case(name));
    let syntax = || invalid("ERR syntax error");
    match verb {
        b"XGROUP" if option(1, b"CREATE") && (n == 5 || n == 6 && option(5, b"MKSTREAM")) => {
            db.xgroup_create(a.at(2), a.at(3), a.at(4), n == 6)?;
            out.extend_from_slice(OK);
        }
        b"XGROUP" if option(1, b"DESTROY") && n == 4 => {
            let deleted = db.xgroup_destroy(a.at(2), a.at(3))?;
            if deleted {
                engine.stream_ready(a.at(2), Some(a.at(3)));
            }
            int(out, i64::from(deleted));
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
        b"XAUTOCLAIM" if n >= 6 => {
            let mut count = 100;
            let mut just_id = false;
            let mut i = 6;
            while i < n {
                if option(i, b"JUSTID") {
                    just_id = true;
                    i += 1;
                } else if option(i, b"COUNT") {
                    count = integer(a.get(i + 1).ok_or_else(syntax)?)?;
                    i += 2;
                } else {
                    return Err(syntax());
                }
            }
            db.visit_xautoclaim(
                a.at(1),
                StreamAutoClaim {
                    group: a.at(2),
                    consumer: a.at(3),
                    min_idle_ms: integer::<i64>(a.at(4))?.max(0) as u64,
                    start: a.at(5),
                    count,
                    just_id,
                },
                |page| {
                    let mut reply = Aggregate::new(out, b'*');
                    reply.bytes(&page.next)?;
                    reply.header(page.entries.len())?;
                    for (id, fields) in page.entries {
                        if just_id {
                            reply.bytes(&id)?;
                        } else {
                            reply.stream_entry(&id, fields)?;
                        }
                    }
                    reply.header(page.deleted.len())?;
                    for id in page.deleted {
                        reply.bytes(&id)?;
                    }
                    reply.finish(3)
                },
            )?;
        }
        _ => return Err(syntax()),
    }
    Ok(())
}

pub(crate) const MAX_READ_STREAMS: usize = 16;

pub(crate) struct Read<'a> {
    args: Args<'a>,
    keys_at: usize,
    streams: usize,
    pub(crate) delivery: Delivery<'a>,
    pub(crate) block: Option<u64>,
}

#[derive(Clone, Copy)]
pub(crate) struct Delivery<'a> {
    pub(crate) group: &'a [u8],
    pub(crate) consumer: &'a [u8],
    pub(crate) count: usize,
    pub(crate) no_ack: bool,
}

impl<'a> Read<'a> {
    pub(crate) fn parse(args: Args<'a>) -> io::Result<Self> {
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
        let mut block = None;
        while i < n && !is(i, b"STREAMS") {
            if is(i, b"NOACK") {
                no_ack = true;
                i += 1;
            } else if is(i, b"COUNT") {
                let n = integer::<i64>(args.get(i + 1).ok_or_else(syntax)?)?.max(0);
                count = usize::try_from(n).unwrap_or(usize::MAX);
                i += 2;
            } else if is(i, b"BLOCK") {
                block = Some(integer::<u64>(args.get(i + 1).ok_or_else(syntax)?)?);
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
            delivery: Delivery {
                group: args.at(2),
                consumer: args.at(3),
                count,
                no_ack,
            },
            block,
        })
    }

    pub(crate) fn keys(&self) -> impl ExactSizeIterator<Item = &'a [u8]> + Clone {
        self.args.tail(self.keys_at).take(self.streams)
    }

    fn ids(&self) -> impl ExactSizeIterator<Item = &'a [u8]> + Clone {
        self.args.tail(self.keys_at + self.streams)
    }

    pub(crate) fn has_history(&self) -> bool {
        self.ids().any(|id| id != b">")
    }

    pub(crate) fn run(self, db: &impl Engine, out: &mut Vec<u8>, v: RespVersion) -> io::Result<()> {
        if self.streams == 1 {
            return self
                .delivery
                .render(
                    &Native::new(Adapter(db)),
                    self.keys().zip(self.ids()).map(|(k, id)| (k, id, true)),
                    out,
                    v,
                )
                .map(|_| ());
        }
        self.delivery
            .atomic(
                db,
                self.keys().zip(self.ids()).map(|(k, id)| (k, id, true)),
                out,
                v,
            )
            .map(|_| ())
    }
}

impl Delivery<'_> {
    fn render<'a, B: NativeBackend>(
        self,
        db: &Native<B>,
        streams: impl Iterator<Item = (&'a [u8], &'a [u8], bool)>,
        out: &mut Vec<u8>,
        v: RespVersion,
    ) -> io::Result<bool> {
        let resp3 = v == RespVersion::Resp3;
        let mut n = 0;
        let mut reply = Aggregate::new(out, if resp3 { b'%' } else { b'*' });
        for (key, after, eligible) in streams {
            if !eligible {
                db.check_stream_group(key, self.group)?;
                continue;
            }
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
                    group: self.group,
                    consumer: self.consumer,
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
        Ok(n != 0)
    }

    pub(crate) fn atomic<'a, E: Engine>(
        self,
        db: &E,
        streams: impl Iterator<Item = (&'a [u8], &'a [u8], bool)> + Clone,
        out: &mut Vec<u8>,
        version: RespVersion,
    ) -> io::Result<bool> {
        if !E::ATOMIC_COMMANDS {
            return Err(invalid(
                "ERR multiple streams or blocking not supported in this mode",
            ));
        }
        let mut keys: Vec<_> = streams.clone().map(|(key, _, _)| key).collect();
        keys.sort_unstable();
        keys.dedup();
        db.commit_commands(&keys, |entries| {
            let mut rows = AtomicRows::new(entries, Instant::now());
            let store = Staged::new(&keys, &mut rows);
            let delivered = self.render(&Native::new(Adapter(&store)), streams, out, version)?;
            Ok((rows.changes, delivered))
        })
    }
}

pub(super) fn read(
    db: &impl Engine,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
) -> io::Result<()> {
    let request = Read::parse(args)?;
    if request.block.is_some() && !request.has_history() {
        return Err(invalid("ERR blocking stream read requires a connection"));
    }
    request.run(db, out, version)
}
