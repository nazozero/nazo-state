//! Translate stream group requests and encode replies before mutating group state.
use super::{Adapter, Aggregate, Args, RespVersion, bulk, int, integer, invalid};
use crate::{
    engine::Engine,
    pipeline::Staged,
    resp::{self, OK},
    transaction::AtomicRows,
};
use nazo_state::native::{
    Native, NativeBackend, PendingRange, StreamAutoClaim, StreamClaim, StreamClaimOptions,
    StreamClaimTime, StreamDeletePolicy, StreamDelivery, StreamNackMode,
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
        b"XGROUP" if n >= 5 && (option(1, b"CREATE") || option(1, b"SETID")) => {
            let create = option(1, b"CREATE");
            let mut mkstream = false;
            let mut entries_read = None;
            let mut i = 5;
            while i < n {
                if create && option(i, b"MKSTREAM") {
                    mkstream = true;
                    i += 1;
                } else if option(i, b"ENTRIESREAD") {
                    let value = integer::<i64>(a.get(i + 1).ok_or_else(syntax)?)?;
                    if value < -1 {
                        return Err(invalid("ERR value for ENTRIESREAD must be positive or -1"));
                    }
                    entries_read = u64::try_from(value).ok();
                    i += 2;
                } else {
                    return Err(syntax());
                }
            }
            if create {
                db.xgroup_create_with_entries(a.at(2), a.at(3), a.at(4), mkstream, entries_read)?;
            } else {
                db.xgroup_setid(a.at(2), a.at(3), a.at(4), entries_read)?;
            }
            out.extend_from_slice(OK);
        }
        b"XGROUP" if option(1, b"DESTROY") && n == 4 => {
            let deleted = db.xgroup_destroy(a.at(2), a.at(3))?;
            int(out, i64::from(deleted));
        }
        b"XGROUP" if n == 5 && (option(1, b"CREATECONSUMER") || option(1, b"DELCONSUMER")) => {
            int(
                out,
                db.xgroup_consumer(a.at(2), a.at(3), a.at(4), option(1, b"DELCONSUMER"))? as i64,
            );
        }
        b"XINFO" if option(1, b"GROUPS") && n == 3 => {
            let mut reply = Aggregate::new(out, b'*');
            let count = db.visit_xinfo_groups(a.at(2), |x| {
                info_map(&mut reply, v, 6)?;
                info_bytes(&mut reply, b"name", x.name)?;
                info_int(&mut reply, v, b"consumers", Some(x.consumers as i128))?;
                info_int(&mut reply, v, b"pending", Some(x.pending as i128))?;
                info_bytes(&mut reply, b"last-delivered-id", &x.last_delivered)?;
                info_int(
                    &mut reply,
                    v,
                    b"entries-read",
                    x.entries_read.map(i128::from),
                )?;
                info_int(&mut reply, v, b"lag", x.lag)
            })?;
            reply.finish(count)?;
        }
        b"XINFO" if option(1, b"CONSUMERS") && n == 4 => {
            let mut reply = Aggregate::new(out, b'*');
            let count = db.visit_xinfo_consumers(a.at(2), a.at(3), |x| {
                info_map(&mut reply, v, 4)?;
                info_bytes(&mut reply, b"name", x.name)?;
                info_int(&mut reply, v, b"pending", Some(x.pending as i128))?;
                info_int(&mut reply, v, b"idle", Some(i128::from(x.idle_ms)))?;
                info_int(
                    &mut reply,
                    v,
                    b"inactive",
                    Some(x.inactive_ms.map_or(-1, i128::from)),
                )
            })?;
            reply.finish(count)?;
        }
        b"XINFO" if option(1, b"STREAM") && option(3, b"FULL") => {
            let count = if n == 4 {
                10
            } else if n == 6 && option(4, b"COUNT") {
                let count = integer::<i64>(a.at(5))?;
                let count = if count < 0 { 10 } else { count };
                if count == 0 {
                    usize::MAX
                } else {
                    usize::try_from(count).unwrap_or(usize::MAX)
                }
            } else {
                return Err(syntax());
            };
            let mut reply = Aggregate::new(out, if v == RespVersion::Resp3 { b'%' } else { b'*' });
            db.visit_xinfo_stream_full(a.at(2), count, |x| info_full(&mut reply, v, x, count))?;
            reply.finish(if v == RespVersion::Resp3 { 15 } else { 30 })?;
        }
        b"XINFO" if n == 2 && option(1, b"HELP") => {
            info_help(
                out,
                &[
                    b"XINFO <subcommand> [<arg> [value] [opt] ...]. Available forms:",
                    b"CONSUMERS <key> <groupname>",
                    b"    List consumers belonging to <groupname>.",
                    b"GROUPS <key>",
                    b"    Inspect groups attached to this stream.",
                    b"STREAM <key> [FULL [COUNT <count>]",
                    b"    Read stream metadata and entry statistics.",
                    b"HELP",
                    b"    Show available subcommands.",
                ],
            )?;
        }
        b"XGROUP" if n == 2 && option(1, b"HELP") => {
            info_help(
                out,
                &[
                    b"XGROUP <subcommand> [<arg> [value] [opt] ...]. Available forms:",
                    b"CREATE <key> <groupname> <id|$> [option]",
                    b"    Start a group with the following options.",
                    b"    * MKSTREAM",
                    b"      Initialize a missing stream with no entries.",
                    b"    * ENTRIESREAD entries_read",
                    b"      Initialize the group's read counter for internal use.",
                    b"CREATECONSUMER <key> <groupname> <consumer>",
                    b"    Register a consumer under this group.",
                    b"DELCONSUMER <key> <groupname> <consumer>",
                    b"    Delete a consumer from this group.",
                    b"DESTROY <key> <groupname>",
                    b"    Delete the group and its delivery state.",
                    b"SETID <key> <groupname> <id|$> [ENTRIESREAD entries_read]",
                    b"    Adjust the group's position and read counter.",
                    b"HELP",
                    b"    Show available subcommands.",
                ],
            )?;
        }
        b"XINFO" if option(1, b"STREAM") && n == 3 => {
            let mut reply = Aggregate::new(out, if v == RespVersion::Resp3 { b'%' } else { b'*' });
            db.visit_xinfo_stream(a.at(2), |x| {
                info_int(&mut reply, v, b"length", Some(x.length as i128))?;
                node_info(&mut reply, v, x.nodes)?;
                info_bytes(&mut reply, b"last-generated-id", &x.last_generated)?;
                info_bytes(&mut reply, b"max-deleted-entry-id", &x.max_deleted)?;
                info_int(
                    &mut reply,
                    v,
                    b"entries-added",
                    Some(i128::from(x.entries_added)),
                )?;
                info_bytes(
                    &mut reply,
                    b"recorded-first-entry-id",
                    x.first.as_ref().map_or(b"0-0", |(id, _)| id.as_slice()),
                )?;
                producer_info(&mut reply, v, x.producer)?;
                info_int(&mut reply, v, b"groups", Some(x.groups as i128))?;
                for (name, entry) in [
                    (b"first-entry".as_slice(), x.first),
                    (b"last-entry".as_slice(), x.last),
                ] {
                    reply.bytes(name)?;
                    if let Some((id, fields)) = entry {
                        reply.stream_entry(&id, fields)?;
                    } else {
                        reply.room(5)?;
                        reply.out.extend_from_slice(resp::nil(v));
                    }
                }
                Ok(())
            })?;
            reply.finish(if v == RespVersion::Resp3 { 16 } else { 32 })?;
        }
        b"XACK" if n >= 4 => {
            let ids: Vec<_> = a.tail(3).collect();
            int(out, db.xack(a.at(1), a.at(2), &ids)? as i64);
        }
        b"XNACK" if n >= 7 => {
            let (mode, ids, retry, force) = (|| {
                let mode = if option(3, b"SILENT") {
                    StreamNackMode::Silent
                } else if option(3, b"FAIL") {
                    StreamNackMode::Fail
                } else if option(3, b"FATAL") {
                    StreamNackMode::Fatal
                } else {
                    return Err(invalid("ERR mode must be SILENT, FAIL, or FATAL"));
                };
                let mut ids = None;
                let mut retry = None;
                let mut force = false;
                let mut i = 4;
                while i < n {
                    if option(i, b"IDS") && i + 1 < n {
                        let count: i32 = integer(a.at(i + 1))
                            .map_err(|_| invalid("ERR numids must be a positive integer"))?;
                        if count < 1 {
                            return Err(invalid("ERR numids must be a positive integer"));
                        }
                        let end = i + 2 + count as usize;
                        if end > n {
                            return Err(invalid("ERR number of IDs doesn't match numids"));
                        }
                        ids = Some(a.tail(i + 2).take(count as usize).collect::<Vec<_>>());
                        i = end;
                    } else if option(i, b"RETRYCOUNT") && i + 1 < n {
                        let count: i64 = integer(a.at(i + 1))?;
                        retry =
                            Some(count.try_into().map_err(|_| {
                                invalid("ERR Invalid RETRYCOUNT value, must be >= 0")
                            })?);
                        i += 2;
                    } else if option(i, b"FORCE") {
                        force = true;
                        i += 1;
                    } else {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            format!(
                                "ERR Unrecognized XNACK option '{}'",
                                String::from_utf8_lossy(a.at(i)).replace(['\r', '\n'], " ")
                            ),
                        ));
                    }
                }
                let ids = ids.ok_or_else(|| invalid("ERR syntax error, expected IDS keyword"))?;
                Ok((mode, ids, retry, force))
            })()
            .or_else(|error: io::Error| {
                db.check_stream_group(a.at(1), a.at(2))?;
                Err(error)
            })?;
            int(
                out,
                db.xnack(a.at(1), a.at(2), mode, &ids, retry, force)? as i64,
            );
        }
        b"XACKDEL" | b"XDELEX" => {
            let ack = verb == b"XACKDEL";
            let mut i = if ack { 3 } else { 2 };
            let mut policy = None;
            let mut ids = None;
            while i < n {
                if option(i, b"IDS") {
                    let count: usize = integer(a.get(i + 1).ok_or_else(syntax)?)?;
                    if count == 0 || count > n.saturating_sub(i + 2) {
                        return Err(syntax());
                    }
                    ids = Some(a.tail(i + 2).take(count).collect::<Vec<_>>());
                    i += 2 + count;
                    continue;
                }
                if policy.is_some() {
                    return Err(syntax());
                }
                policy = Some(if option(i, b"KEEPREF") {
                    StreamDeletePolicy::KeepReferences
                } else if option(i, b"DELREF") {
                    StreamDeletePolicy::DeleteReferences
                } else if option(i, b"ACKED") {
                    StreamDeletePolicy::Acked
                } else {
                    return Err(syntax());
                });
                i += 1;
            }
            let ids = ids.ok_or_else(syntax)?;
            let policy = policy.unwrap_or(StreamDeletePolicy::KeepReferences);
            let reply = Aggregate::new(out, b'*');
            reply.room(16 + 5 * ids.len())?;
            let status = if ack {
                db.xackdel(a.at(1), a.at(2), &ids, policy)?
            } else {
                db.xdelex(a.at(1), &ids, policy)?
            };
            for &item in &status {
                int(reply.out, i64::from(item));
            }
            reply.finish(status.len())?;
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
                    count: super::count_limit(integer(a.at(offset + 2))?),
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
                int(reply.out, row.idle_ms);
                int(reply.out, row.deliveries.min(i64::MAX as u64) as i64);
            }
            reply.finish(n)?;
        }
        b"XCLAIM" if n >= 6 => {
            let mut options = StreamClaimOptions::default();
            let mut i = 5;
            let mut ids = Vec::new();
            while i < n
                && ![
                    b"FORCE".as_slice(),
                    b"JUSTID",
                    b"IDLE",
                    b"TIME",
                    b"RETRYCOUNT",
                    b"LASTID",
                ]
                .iter()
                .any(|name| option(i, name))
            {
                ids.push(a.at(i));
                i += 1;
            }
            while i < n {
                if option(i, b"FORCE") {
                    options.force = true;
                } else if option(i, b"JUSTID") {
                    options.just_id = true;
                } else if option(i, b"IDLE") || option(i, b"TIME") {
                    let ms = integer(a.get(i + 1).ok_or_else(syntax)?)?;
                    options.time = Some(if option(i, b"IDLE") {
                        StreamClaimTime::Idle(ms)
                    } else {
                        StreamClaimTime::UnixMillis(ms)
                    });
                    i += 1;
                } else if option(i, b"RETRYCOUNT") {
                    options.retry_count = Some(integer(a.get(i + 1).ok_or_else(syntax)?)?);
                    i += 1;
                } else if option(i, b"LASTID") {
                    options.last_id = Some(a.get(i + 1).ok_or_else(syntax)?);
                    i += 1;
                } else {
                    return Err(syntax());
                }
                i += 1;
            }
            let just_id = options.just_id;
            let mut reply = Aggregate::new(out, b'*');
            let n = db.visit_xclaim(
                a.at(1),
                StreamClaim {
                    group: a.at(2),
                    consumer: a.at(3),
                    min_idle_ms: integer::<i64>(a.at(4))?.max(0) as u64,
                    ids: &ids,
                    options,
                },
                |id, fields| {
                    if just_id {
                        reply.bytes(id)?;
                    } else {
                        reply.stream_entry(id, fields)?;
                    }
                    // The final array count can grow by two decimal digits.
                    reply.room(5)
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
                    count = super::parse_limit(a.get(i + 1).ok_or_else(syntax)?)?;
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

fn info_help(out: &mut Vec<u8>, lines: &[&[u8]]) -> io::Result<()> {
    let reply = Aggregate::new(out, b'*');
    for line in lines {
        reply.room(line.len() + 3)?;
        reply.out.push(b'+');
        reply.out.extend_from_slice(line);
        reply.out.extend_from_slice(b"\r\n");
    }
    reply.finish(lines.len())
}

fn node_info(reply: &mut Aggregate<'_>, v: RespVersion, nodes: (usize, usize)) -> io::Result<()> {
    info_int(reply, v, b"radix-tree-keys", Some(nodes.0 as i128))?;
    info_int(reply, v, b"radix-tree-nodes", Some(nodes.1 as i128))
}
fn producer_info(
    reply: &mut Aggregate<'_>,
    v: RespVersion,
    info: nazo_state::native::StreamProducerInfo,
) -> io::Result<()> {
    for (name, n) in [
        (b"idmp-duration".as_slice(), i128::from(info.duration)),
        (b"idmp-maxsize", info.max_size as i128),
        (b"pids-tracked", info.producers as i128),
        (b"iids-tracked", info.entries as i128),
        (b"iids-added", i128::from(info.added)),
        (b"iids-duplicates", i128::from(info.duplicates)),
    ] {
        info_int(reply, v, name, Some(n))?;
    }
    Ok(())
}

fn info_full(
    reply: &mut Aggregate<'_>,
    v: RespVersion,
    x: nazo_state::native::StreamFullInfo<'_, '_>,
    count: usize,
) -> io::Result<()> {
    info_int(reply, v, b"length", Some(x.length as i128))?;
    node_info(reply, v, x.nodes)?;
    info_bytes(reply, b"last-generated-id", &x.last_generated)?;
    info_bytes(reply, b"max-deleted-entry-id", &x.max_deleted)?;
    info_int(
        reply,
        v,
        b"entries-added",
        Some(i128::from(x.entries_added)),
    )?;
    info_bytes(reply, b"recorded-first-entry-id", &x.first_id)?;
    producer_info(reply, v, x.producer)?;
    reply.bytes(b"entries")?;
    reply.header(x.length.min(count))?;
    for row in x.records {
        let (id, fields) = row?;
        reply.stream_entry(&id, fields)?;
    }
    reply.bytes(b"groups")?;
    reply.header(x.groups.len())?;
    for group in x.groups {
        info_map(reply, v, 8)?;
        info_bytes(reply, b"name", group.name)?;
        info_bytes(reply, b"last-delivered-id", &group.last_delivered)?;
        info_int(
            reply,
            v,
            b"entries-read",
            group.entries_read.map(i128::from),
        )?;
        info_int(reply, v, b"lag", group.lag)?;
        let pending = group.pending();
        info_int(reply, v, b"pel-count", Some(pending.len() as i128))?;
        info_int(
            reply,
            v,
            b"nacked-count",
            Some(group.nacked_count() as i128),
        )?;
        reply.bytes(b"pending")?;
        reply.header(pending.len().min(count))?;
        for row in pending.take(count) {
            info_pending(reply, row, true)?;
        }
        let consumers = group.consumers();
        reply.bytes(b"consumers")?;
        reply.header(consumers.len())?;
        for consumer in consumers {
            info_map(reply, v, 5)?;
            info_bytes(reply, b"name", consumer.name)?;
            info_int(reply, v, b"seen-time", Some(i128::from(consumer.seen_ms)))?;
            info_int(
                reply,
                v,
                b"active-time",
                Some(consumer.active_ms.map_or(-1, i128::from)),
            )?;
            let count_all = consumer.pending_count();
            info_int(reply, v, b"pel-count", Some(count_all as i128))?;
            reply.bytes(b"pending")?;
            reply.header(count_all.min(count))?;
            for row in consumer.pending().take(count) {
                info_pending(reply, row, false)?;
            }
        }
    }
    Ok(())
}

fn info_pending(
    reply: &mut Aggregate<'_>,
    row: nazo_state::native::StreamFullPending<'_>,
    owner: bool,
) -> io::Result<()> {
    reply.header(3 + usize::from(owner))?;
    reply.bytes(&row.id)?;
    if owner {
        reply.bytes(row.consumer)?;
    }
    reply.room(48)?;
    int(reply.out, row.delivered_at_ms as i64);
    int(reply.out, row.deliveries.min(i64::MAX as u64) as i64);
    Ok(())
}

fn info_map(reply: &mut Aggregate<'_>, v: RespVersion, count: usize) -> io::Result<()> {
    let mut buf = [0; 24];
    let line = if v == RespVersion::Resp3 {
        resp::numeric_line(&mut buf, b'%', count as i64)
    } else {
        resp::numeric_line(&mut buf, b'*', (count * 2) as i64)
    };
    reply.room(line.len())?;
    reply.out.extend_from_slice(line);
    Ok(())
}

fn info_bytes(reply: &mut Aggregate<'_>, field: &[u8], bytes: &[u8]) -> io::Result<()> {
    reply.bytes(field)?;
    reply.bytes(bytes)
}

fn info_int(
    reply: &mut Aggregate<'_>,
    v: RespVersion,
    field: &[u8],
    n: Option<i128>,
) -> io::Result<()> {
    reply.bytes(field)?;
    reply.room(24)?;
    if let Some(n) = n {
        int(
            reply.out,
            n.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64,
        );
    } else {
        reply.out.extend_from_slice(resp::nil(v));
    }
    Ok(())
}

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
    pub(crate) limits: super::StreamLimits,
    pub(crate) no_ack: bool,
    pub(crate) claim: Option<u64>,
}

impl<'a> Read<'a> {
    pub(crate) fn parse(args: Args<'a>) -> io::Result<Self> {
        super::check_stream_arity(args)?;
        let n = args.len();
        let is = |at, name: &[u8]| {
            args.get(at)
                .is_some_and(|arg| arg.eq_ignore_ascii_case(name))
        };
        let syntax = || invalid("ERR syntax error");
        let mut group = None;
        let mut claim = None;
        let mut i = 1;
        let mut count = 0;
        let mut limits = super::StreamLimits::default();
        let mut no_ack = false;
        let mut block = None;
        while i < n && !is(i, b"STREAMS") {
            if is(i, b"GROUP") {
                group = Some((
                    args.get(i + 1).ok_or_else(syntax)?,
                    args.get(i + 2).ok_or_else(syntax)?,
                ));
                i += 3;
            } else if is(i, b"CLAIM") {
                let value: i64 = integer(args.get(i + 1).ok_or_else(syntax)?)
                    .map_err(|_| invalid("ERR min-idle-time is not an integer or out of range"))?;
                claim = Some(
                    value
                        .try_into()
                        .map_err(|_| invalid("ERR min-idle-time must be a positive integer"))?,
                );
                i += 2;
            } else if is(i, b"NOACK") {
                no_ack = true;
                i += 1;
            } else if is(i, b"COUNT") {
                let n = integer::<i64>(args.get(i + 1).ok_or_else(syntax)?)?.max(0);
                count = usize::try_from(n).unwrap_or(usize::MAX);
                i += 2;
            } else if is(i, b"BLOCK") {
                block = Some(integer::<u64>(args.get(i + 1).ok_or_else(syntax)?)?);
                i += 2;
            } else if limits.set(args.at(i), args.get(i + 1).ok_or_else(syntax)?)? {
                i += 2;
            } else {
                return Err(syntax());
            }
        }
        limits.validate(count)?;
        let (group, consumer) =
            group.ok_or_else(|| invalid("ERR Missing GROUP option for XREADGROUP"))?;
        let args_after_marker = n.saturating_sub(i + 1);
        if args_after_marker < 2 || !args_after_marker.is_multiple_of(2) {
            return Err(syntax());
        }
        let streams = args_after_marker / 2;
        Ok(Self {
            args,
            keys_at: i + 1,
            streams,
            delivery: Delivery {
                group,
                consumer,
                claim,
                count,
                no_ack,
                limits,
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
                    true,
                    out,
                    v,
                )
                .map(|_| ());
        }
        self.delivery
            .atomic(
                db,
                self.keys().zip(self.ids()).map(|(k, id)| (k, id, true)),
                true,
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
        record_empty_attempt: bool,
        out: &mut Vec<u8>,
        v: RespVersion,
    ) -> io::Result<(bool, Option<u64>)> {
        let mut next_delay = None;
        let resp3 = v == RespVersion::Resp3;
        let mut n = 0;
        let mut reply = Aggregate::new(out, if resp3 { b'%' } else { b'*' });
        let mut emitted = 0;
        for (key, after, eligible) in streams {
            if !eligible || self.limits.exhausted(&reply, emitted, 1) {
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
            let mut stopped = false;
            let (delivered, delay) = db.visit_xreadgroup_bounded(
                key,
                StreamDelivery {
                    group: self.group,
                    consumer: self.consumer,
                    after,
                    count: self.count,
                    no_ack: self.no_ack,
                },
                record_empty_attempt,
                self.claim,
                |id, fields, claim| {
                    if self.limits.exhausted(&reply, emitted, 2) {
                        stopped = true;
                        return Ok(false);
                    }
                    emitted += 1;
                    if let Some(fields) = fields {
                        if let Some((idle, deliveries)) = claim {
                            reply.header(4)?;
                            reply.stream_body(id, fields)?;
                            reply.room(48)?;
                            int(reply.out, idle.min(i64::MAX as u64) as i64);
                            int(reply.out, deliveries.min(i64::MAX as u64) as i64);
                        } else {
                            reply.stream_entry(id, fields)?;
                        }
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
                    // Reserve the largest possible decimal lengths before
                    // publishing consumer-group state.
                    reply.room(2 * (usize::MAX.ilog10() as usize + 1))?;
                    Ok(true)
                },
            )?;
            if let Some(delay) = delay {
                next_delay = Some(next_delay.map_or(delay, |old: u64| old.min(delay)));
            }
            if delivered == 0 && after == b">" && !stopped {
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
        Ok((n != 0, next_delay))
    }

    pub(crate) fn atomic<'a, E: Engine>(
        self,
        db: &E,
        streams: impl Iterator<Item = (&'a [u8], &'a [u8], bool)> + Clone,
        record_empty_attempt: bool,
        out: &mut Vec<u8>,
        version: RespVersion,
    ) -> io::Result<(bool, Option<u64>)> {
        if !db.atomic_commands() {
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
            let delivered = self.render(
                &Native::new(Adapter(&store)),
                streams,
                record_empty_attempt,
                out,
                version,
            )?;
            Ok((rows.changes, delivered))
        })
    }
}

pub(super) fn read<E: Engine>(
    db: &E,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
) -> io::Result<()> {
    let request = Read::parse(args)?;
    if !db.is_staged() && request.block.is_some() && !request.has_history() {
        return Err(invalid("ERR blocking stream read requires a connection"));
    }
    request.run(db, out, version)
}
