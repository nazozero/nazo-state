//! Translate stream group requests and encode replies before mutating group state.
use super::{
    Adapter, Aggregate, Args, NativeExecution, ReplyLimits, RespVersion, bulk, int, integer,
    invalid,
};
use crate::{engine::Engine, pipeline::Staged, resp, transaction::AtomicRows};
use nazo_state::native::{
    Native, NativeBackend, PendingEntry, PendingRange, PendingSummary, StreamAutoClaim,
    StreamClaim, StreamClaimOptions, StreamClaimTime, StreamDeletePolicy, StreamDelivery,
    StreamNackMode,
};
use std::{io, time::Instant};

pub(super) fn execute(
    engine: &impl Engine,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<()> {
    let execution = exec.budget;
    let work = execution.collection_work();
    let sink = &mut exec.sink;
    let db = Native::new(Adapter::new(engine));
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
                db.xgroup_create_with_budget(
                    a.at(2),
                    a.at(3),
                    a.at(4),
                    mkstream,
                    entries_read,
                    work,
                )?;
            } else {
                db.xgroup_setid_with_budget(a.at(2), a.at(3), a.at(4), entries_read, work)?;
            }
            super::scalar_ok(sink, out);
        }
        b"XGROUP" if option(1, b"DESTROY") && n == 4 => {
            let deleted = db.xgroup_destroy_with_budget(a.at(2), a.at(3), work)?;
            super::scalar_integer(sink, out, i64::from(deleted));
        }
        b"XGROUP" if n == 5 && (option(1, b"CREATECONSUMER") || option(1, b"DELCONSUMER")) => {
            super::scalar_integer(
                sink,
                out,
                db.xgroup_consumer_with_budget(
                    a.at(2),
                    a.at(3),
                    a.at(4),
                    option(1, b"DELCONSUMER"),
                    work,
                )? as i64,
            );
        }
        b"XINFO" if option(1, b"GROUPS") && n == 3 => {
            render_info(&db, a.at(2), InfoQuery::Groups, out, v, exec)?
        }
        b"XINFO" if option(1, b"CONSUMERS") && n == 4 => {
            render_info(&db, a.at(2), InfoQuery::Consumers(a.at(3)), out, v, exec)?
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
            render_info(&db, a.at(2), InfoQuery::Full(count), out, v, exec)?;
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
            render_info(&db, a.at(2), InfoQuery::Stream, out, v, exec)?
        }
        b"XACK" if n >= 4 => {
            let ids: Vec<_> = a.tail(3).collect();
            super::scalar_integer(
                sink,
                out,
                db.xack_with_budget(a.at(1), a.at(2), &ids, work)? as i64,
            );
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
            super::scalar_integer(
                sink,
                out,
                db.xnack_with_budget(a.at(1), a.at(2), mode, &ids, (retry, force), work)? as i64,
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
            if execution.reply_limits().is_some_and(|limits| {
                ids.len() >= limits.nodes
                    || 16usize.saturating_add(5usize.saturating_mul(ids.len())) > limits.frame_bytes
            }) {
                return Err(invalid("ERR command reply exceeds budget"));
            }
            // Reserve the ordinary wire capacity before committing; scripts
            // project the same native statuses directly.
            let reply = if sink.is_none() {
                let reply = Aggregate::new(out, b'*');
                reply.room(16 + 5 * ids.len())?;
                Some(reply)
            } else {
                None
            };
            let status = if ack {
                db.xackdel_with_budget(a.at(1), a.at(2), &ids, policy, work)?
            } else {
                db.xdelex_with_budget(a.at(1), &ids, policy, work)?
            };
            if let Some(reply) = reply {
                for &item in &status {
                    int(reply.out, i64::from(item));
                }
                reply.finish(status.len())?;
            } else {
                #[cfg(feature = "lua")]
                {
                    let values: smallvec::SmallVec<[i64; 8]> =
                        status.iter().map(|&x| i64::from(x)).collect();
                    super::numeric_slice(sink, out, &values, v);
                }
            }
        }
        b"XPENDING" if n == 3 => {
            let pending = db.xpending_with_budget(
                a.at(1),
                a.at(2),
                work,
                execution.reply_limits().map(|limits| {
                    (
                        limits.nodes.saturating_sub(5) / 3,
                        limits.frame_bytes,
                        limits.value_bytes,
                    )
                }),
            )?;
            let _bound = execution
                .reply_limits()
                .map(|limits| pending_summary_bound(&pending, limits))
                .transpose()?;
            #[cfg(feature = "lua")]
            if let Some(emit) = sink.as_deref_mut() {
                let bound = match _bound {
                    Some(bound) => bound,
                    None => pending_summary_bound(&pending, ReplyLimits::SERVICE)?,
                };
                let mut page = Some(pending);
                emit(
                    out,
                    crate::engine::ReadReply::PendingSummary(&mut page, bound),
                );
                return Ok(());
            }
            wire_pending_summary(out, &pending, v)?;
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
            let rows = db.xpending_range_with_budget(
                a.at(1),
                a.at(2),
                PendingRange {
                    start: a.at(offset),
                    end: a.at(offset + 1),
                    count: integer::<i64>(a.at(offset + 2))?.max(0) as usize,
                    consumer: a.get(offset + 3),
                    min_idle_ms: idle,
                },
                work,
                execution.reply_limits().map(|limits| {
                    (
                        limits.nodes.saturating_sub(1) / 5,
                        limits.frame_bytes,
                        limits.value_bytes,
                    )
                }),
            )?;
            let _bound = execution
                .reply_limits()
                .map(|limits| pending_range_bound(&rows, limits))
                .transpose()?;
            #[cfg(feature = "lua")]
            if let Some(emit) = sink.as_deref_mut() {
                let bound = match _bound {
                    Some(bound) => bound,
                    None => pending_range_bound(&rows, ReplyLimits::SERVICE)?,
                };
                let mut rows = rows;
                emit(out, crate::engine::ReadReply::PendingRows(&mut rows, bound));
                return Ok(());
            }
            wire_pending_rows(out, &rows)?;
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
            let request = StreamClaim {
                group: a.at(2),
                consumer: a.at(3),
                min_idle_ms: integer::<i64>(a.at(4))?.max(0) as u64,
                ids: &ids,
                options,
            };
            #[cfg(feature = "lua")]
            if let Some(limits) = execution
                .reply_limits()
                .or_else(|| sink.is_some().then_some(ReplyLimits::SERVICE))
            {
                let mut page = projected::ClaimPage::new(v, just_id, limits, work);
                db.visit_xclaim_with_budget(a.at(1), request, work, |id, fields| {
                    page.entry(id, fields)
                })?;
                if let Some(emit) = sink.as_deref_mut() {
                    let mut page = Some(page);
                    emit(out, crate::engine::ReadReply::ClaimRead(&mut page));
                } else {
                    page.append(out, v);
                }
                return Ok(());
            }
            let mut reply = Aggregate::new(out, b'*');
            let n = db.visit_xclaim(a.at(1), request, |id, fields| {
                if just_id {
                    reply.bytes(id)?;
                } else {
                    reply.stream_entry(id, fields)?;
                }
                // The final array count can grow by two decimal digits.
                reply.room(5)
            })?;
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
            let request = StreamAutoClaim {
                group: a.at(2),
                consumer: a.at(3),
                min_idle_ms: integer::<i64>(a.at(4))?.max(0) as u64,
                start: a.at(5),
                count,
                just_id,
            };
            #[cfg(feature = "lua")]
            if let Some(limits) = execution
                .reply_limits()
                .or_else(|| sink.is_some().then_some(ReplyLimits::SERVICE))
            {
                let mut page = projected::ClaimPage::new(v, just_id, limits, work);
                db.visit_xautoclaim_with_budget(a.at(1), request, work, |native| {
                    page.begin_auto(&native.next)?;
                    for (id, fields) in native.entries {
                        page.entry(&id, fields)?;
                    }
                    for id in native.deleted {
                        page.deleted(&id)?;
                    }
                    Ok(())
                })?;
                if let Some(emit) = sink.as_deref_mut() {
                    let mut page = Some(page);
                    emit(out, crate::engine::ReadReply::ClaimRead(&mut page));
                } else {
                    page.append(out, v);
                }
                return Ok(());
            }
            db.visit_xautoclaim(a.at(1), request, |page| {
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
            })?;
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

enum InfoQuery<'a> {
    Groups,
    Consumers(&'a [u8]),
    Stream,
    Full(usize),
}
trait InfoOutput {
    fn header(&mut self, n: usize) -> io::Result<()>;
    fn map(&mut self, v: RespVersion, n: usize) -> io::Result<()>;
    fn bytes(&mut self, value: &[u8]) -> io::Result<()>;
    fn number(&mut self, n: i64) -> io::Result<()>;
    fn nil(&mut self, v: RespVersion) -> io::Result<()>;
    fn stream_entry(
        &mut self,
        id: &[u8],
        fields: nazo_state::native::StreamFieldsRef<'_>,
    ) -> io::Result<()> {
        self.header(2)?;
        self.bytes(id)?;
        self.header(fields.len() * 2)?;
        for field in fields {
            let (name, value) = field?;
            self.bytes(name)?;
            self.bytes(value)?;
        }
        Ok(())
    }
}
impl InfoOutput for Aggregate<'_> {
    fn header(&mut self, n: usize) -> io::Result<()> {
        Aggregate::header(self, n)
    }
    fn map(&mut self, v: RespVersion, n: usize) -> io::Result<()> {
        let mut buf = [0; 24];
        let line = if v == RespVersion::Resp3 {
            resp::numeric_line(&mut buf, b'%', n as i64)
        } else {
            resp::numeric_line(&mut buf, b'*', (n * 2) as i64)
        };
        self.room(line.len())?;
        self.out.extend_from_slice(line);
        Ok(())
    }
    fn bytes(&mut self, value: &[u8]) -> io::Result<()> {
        Aggregate::bytes(self, value)
    }
    fn number(&mut self, n: i64) -> io::Result<()> {
        self.room(24)?;
        int(self.out, n);
        Ok(())
    }
    fn nil(&mut self, v: RespVersion) -> io::Result<()> {
        self.room(5)?;
        self.out.extend_from_slice(resp::nil(v));
        Ok(())
    }
    fn stream_entry(
        &mut self,
        id: &[u8],
        fields: nazo_state::native::StreamFieldsRef<'_>,
    ) -> io::Result<()> {
        Aggregate::stream_entry(self, id, fields)
    }
}
#[cfg(feature = "lua")]
#[path = "stream_info_reply.rs"]
pub(crate) mod info_projected;

fn render_info<B: NativeBackend>(
    db: &Native<B>,
    key: &[u8],
    query: InfoQuery<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<()> {
    let map = matches!(query, InfoQuery::Stream | InfoQuery::Full(_)) && v == RespVersion::Resp3;
    #[cfg(feature = "lua")]
    if let Some(limits) = exec
        .budget
        .reply_limits()
        .or_else(|| exec.sink.is_some().then_some(ReplyLimits::SERVICE))
    {
        let mut page = info_projected::InfoPage::new(map, limits);
        let count = render_info_into(db, key, query, &mut page, v, exec.budget.collection_work())?;
        page.finish(count)?;
        if let Some(emit) = exec.sink.as_deref_mut() {
            let mut page = Some(page);
            emit(out, crate::engine::ReadReply::StreamInfo(&mut page));
        } else {
            page.append(out, v);
        }
        return Ok(());
    }
    let mut reply = Aggregate::new(out, if map { b'%' } else { b'*' });
    let count = render_info_into(db, key, query, &mut reply, v, exec.budget.collection_work())?;
    reply.finish(count)
}
fn render_info_into<B: NativeBackend>(
    db: &Native<B>,
    key: &[u8],
    query: InfoQuery<'_>,
    reply: &mut impl InfoOutput,
    v: RespVersion,
    work: Option<usize>,
) -> io::Result<usize> {
    match query {
        InfoQuery::Groups => db.visit_xinfo_groups_with_budget(key, work, |x| {
            info_map(reply, v, 6)?;
            info_bytes(reply, b"name", x.name)?;
            info_int(reply, v, b"consumers", Some(x.consumers as i128))?;
            info_int(reply, v, b"pending", Some(x.pending as i128))?;
            info_bytes(reply, b"last-delivered-id", &x.last_delivered)?;
            info_int(reply, v, b"entries-read", x.entries_read.map(i128::from))?;
            info_int(reply, v, b"lag", x.lag)
        }),
        InfoQuery::Consumers(group) => {
            db.visit_xinfo_consumers_with_budget(key, group, work, |x| {
                info_map(reply, v, 4)?;
                info_bytes(reply, b"name", x.name)?;
                info_int(reply, v, b"pending", Some(x.pending as i128))?;
                info_int(reply, v, b"idle", Some(i128::from(x.idle_ms)))?;
                info_int(
                    reply,
                    v,
                    b"inactive",
                    Some(x.inactive_ms.map_or(-1, i128::from)),
                )
            })
        }
        InfoQuery::Full(count) => {
            db.visit_xinfo_stream_full_with_budget(key, count, work, |x| {
                info_full(reply, v, x, count)
            })?;
            Ok(if v == RespVersion::Resp3 { 15 } else { 30 })
        }
        InfoQuery::Stream => {
            db.visit_xinfo_stream_with_budget(key, work, |x| {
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
                info_bytes(
                    reply,
                    b"recorded-first-entry-id",
                    x.first.as_ref().map_or(b"0-0", |(id, _)| id.as_slice()),
                )?;
                producer_info(reply, v, x.producer)?;
                info_int(reply, v, b"groups", Some(x.groups as i128))?;
                for (name, entry) in [
                    (b"first-entry".as_slice(), x.first),
                    (b"last-entry".as_slice(), x.last),
                ] {
                    reply.bytes(name)?;
                    if let Some((id, fields)) = entry {
                        reply.stream_entry(&id, fields)?;
                    } else {
                        reply.nil(v)?;
                    }
                }
                Ok(())
            })?;
            Ok(if v == RespVersion::Resp3 { 16 } else { 32 })
        }
    }
}

fn node_info(reply: &mut impl InfoOutput, v: RespVersion, nodes: (usize, usize)) -> io::Result<()> {
    info_int(reply, v, b"radix-tree-keys", Some(nodes.0 as i128))?;
    info_int(reply, v, b"radix-tree-nodes", Some(nodes.1 as i128))
}
fn producer_info(
    reply: &mut impl InfoOutput,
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
    reply: &mut impl InfoOutput,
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
    reply: &mut impl InfoOutput,
    row: nazo_state::native::StreamFullPending<'_>,
    owner: bool,
) -> io::Result<()> {
    reply.header(3 + usize::from(owner))?;
    reply.bytes(&row.id)?;
    if owner {
        reply.bytes(row.consumer)?;
    }
    reply.number(row.delivered_at_ms as i64)?;
    reply.number(row.deliveries.min(i64::MAX as u64) as i64)?;
    Ok(())
}

fn info_map(reply: &mut impl InfoOutput, v: RespVersion, count: usize) -> io::Result<()> {
    reply.map(v, count)
}

fn info_bytes(reply: &mut impl InfoOutput, field: &[u8], bytes: &[u8]) -> io::Result<()> {
    reply.bytes(field)?;
    reply.bytes(bytes)
}

fn info_int(
    reply: &mut impl InfoOutput,
    v: RespVersion,
    field: &[u8],
    n: Option<i128>,
) -> io::Result<()> {
    reply.bytes(field)?;
    if let Some(n) = n {
        reply.number(n.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64)
    } else {
        reply.nil(v)
    }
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

    #[cfg(feature = "lua")]
    fn project(
        self,
        db: &impl Engine,
        v: RespVersion,
        limits: ReplyLimits,
        work: Option<usize>,
    ) -> io::Result<Option<projected::GroupPage>> {
        let mut page = projected::GroupPage::new(v, limits, work);
        let streams = self.keys().zip(self.ids()).map(|(k, id)| (k, id, true));
        // Use atomic staging even for a single script stream so budget errors
        // cannot leave partial consumer state in the surrounding transaction.
        let (ready, _) = self.delivery.atomic_into(db, streams, true, &mut page)?;
        Ok(ready.then_some(page))
    }

    pub(crate) fn run(self, db: &impl Engine, out: &mut Vec<u8>, v: RespVersion) -> io::Result<()> {
        if self.streams == 1 {
            return self
                .delivery
                .render(
                    &Native::new(Adapter::new(db)),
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

trait GroupOutput {
    fn work(&self) -> Option<usize> {
        None
    }
    fn exhausted(&self, limits: super::StreamLimits, emitted: usize, in_stream: bool) -> bool;
    fn begin(&mut self, key: &[u8]) -> io::Result<()>;
    fn entry(
        &mut self,
        id: &[u8],
        fields: Option<nazo_state::native::StreamFieldsRef<'_>>,
        claim: Option<(u64, u64)>,
    ) -> io::Result<()>;
    fn end(&mut self, include: bool, delivered: usize) -> io::Result<()>;
    fn finish(&mut self, count: usize) -> io::Result<()>;
}

struct WireGroup<'a> {
    reply: Aggregate<'a>,
    version: RespVersion,
    start: usize,
    entries: usize,
}
impl<'a> WireGroup<'a> {
    fn new(out: &'a mut Vec<u8>, version: RespVersion) -> Self {
        Self {
            reply: Aggregate::new(
                out,
                if version == RespVersion::Resp3 {
                    b'%'
                } else {
                    b'*'
                },
            ),
            version,
            start: 0,
            entries: 0,
        }
    }
}
impl GroupOutput for WireGroup<'_> {
    fn exhausted(&self, limits: super::StreamLimits, emitted: usize, in_stream: bool) -> bool {
        limits.exhausted(&self.reply, emitted, if in_stream { 2 } else { 1 })
    }
    fn begin(&mut self, key: &[u8]) -> io::Result<()> {
        self.start = self.reply.out.len();
        if self.version == RespVersion::Resp2 {
            self.reply.header(2)?;
        }
        self.reply.bytes(key)?;
        self.entries = self.reply.out.len();
        self.reply.header(0)
    }
    fn entry(
        &mut self,
        id: &[u8],
        fields: Option<nazo_state::native::StreamFieldsRef<'_>>,
        claim: Option<(u64, u64)>,
    ) -> io::Result<()> {
        let reply = &mut self.reply;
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
            let nil = if self.version == RespVersion::Resp3 {
                b"_\r\n".as_slice()
            } else {
                b"*-1\r\n"
            };
            reply.room(nil.len())?;
            reply.out.extend_from_slice(nil);
        }
        reply.room(2 * (usize::MAX.ilog10() as usize + 1))
    }
    fn end(&mut self, include: bool, delivered: usize) -> io::Result<()> {
        if include {
            self.reply.finish_at(self.entries, delivered)
        } else {
            self.reply.out.truncate(self.start);
            Ok(())
        }
    }
    fn finish(&mut self, count: usize) -> io::Result<()> {
        let reply = &mut self.reply;
        if count == 0 {
            reply.out.truncate(reply.start);
            reply
                .out
                .extend_from_slice(if self.version == RespVersion::Resp3 {
                    b"_\r\n"
                } else {
                    b"*-1\r\n"
                });
            Ok(())
        } else {
            reply.finish_at(reply.start, count)
        }
    }
}

#[cfg(feature = "lua")]
#[path = "stream_delivery_reply.rs"]
pub(crate) mod projected;

impl Delivery<'_> {
    fn render<'a, B: NativeBackend>(
        self,
        db: &Native<B>,
        streams: impl Iterator<Item = (&'a [u8], &'a [u8], bool)>,
        record_empty_attempt: bool,
        out: &mut Vec<u8>,
        v: RespVersion,
    ) -> io::Result<(bool, Option<u64>)> {
        self.render_into(
            db,
            streams,
            record_empty_attempt,
            &mut WireGroup::new(out, v),
        )
    }

    fn render_into<'a, B: NativeBackend, R: GroupOutput>(
        self,
        db: &Native<B>,
        streams: impl Iterator<Item = (&'a [u8], &'a [u8], bool)>,
        record_empty_attempt: bool,
        reply: &mut R,
    ) -> io::Result<(bool, Option<u64>)> {
        let mut next_delay = None;
        let mut n = 0;
        let mut emitted = 0;
        let work = reply.work();
        for (key, after, eligible) in streams {
            if !eligible || reply.exhausted(self.limits, emitted, false) {
                db.check_stream_group_with_budget(key, self.group, work)?;
                continue;
            }
            reply.begin(key)?;
            let mut stopped = false;
            let (delivered, delay) = db.visit_xreadgroup_with_budget(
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
                work,
                |id, fields, claim| {
                    if reply.exhausted(self.limits, emitted, true) {
                        stopped = true;
                        return Ok(false);
                    }
                    reply.entry(id, fields, claim)?;
                    emitted += 1;
                    Ok(true)
                },
            )?;
            if let Some(delay) = delay {
                next_delay = Some(next_delay.map_or(delay, |old: u64| old.min(delay)));
            }
            let include = delivered != 0 || after != b">" || stopped;
            reply.end(include, delivered)?;
            n += usize::from(include);
        }
        reply.finish(n)?;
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
        self.atomic_into(
            db,
            streams,
            record_empty_attempt,
            &mut WireGroup::new(out, version),
        )
    }

    fn atomic_into<'a, E: Engine, R: GroupOutput>(
        self,
        db: &E,
        streams: impl Iterator<Item = (&'a [u8], &'a [u8], bool)> + Clone,
        record_empty_attempt: bool,
        reply: &mut R,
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
            let delivered = self.render_into(
                &Native::new(Adapter::new(&store)),
                streams,
                record_empty_attempt,
                reply,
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
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<()> {
    let request = Read::parse(args)?;
    if !db.is_staged() && request.block.is_some() && !request.has_history() {
        return Err(invalid("ERR blocking stream read requires a connection"));
    }

    #[cfg(feature = "lua")]
    if let Some(limits) = exec
        .budget
        .reply_limits()
        .or_else(|| exec.sink.is_some().then_some(ReplyLimits::SERVICE))
    {
        let mut page = request.project(db, version, limits, exec.budget.collection_work())?;
        if let Some(emit) = exec.sink.as_deref_mut() {
            let reply = if page.is_some() {
                crate::engine::ReadReply::GroupRead(&mut page)
            } else {
                crate::engine::ReadReply::Null
            };
            emit(out, reply);
        } else if let Some(page) = page {
            page.append(out, version);
        } else {
            out.extend_from_slice(if version == RespVersion::Resp3 {
                b"_\r\n"
            } else {
                b"*-1\r\n"
            });
        }
        return Ok(());
    }
    let _ = exec;
    request.run(db, out, version)
}

pub(crate) fn wire_pending_summary(
    out: &mut Vec<u8>,
    pending: &PendingSummary,
    v: RespVersion,
) -> io::Result<()> {
    out.extend_from_slice(b"*4\r\n");
    int(out, pending.count as i64);
    for id in [&pending.first, &pending.last] {
        if let Some(id) = id {
            bulk(out, Some(id));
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
        for (name, count) in &pending.consumers {
            reply.header(2)?;
            reply.bytes(name)?;
            reply.bytes(count.to_string().as_bytes())?;
        }
        reply.finish(pending.consumers.len())?;
    }
    Ok(())
}

pub(crate) fn wire_pending_rows(out: &mut Vec<u8>, rows: &[PendingEntry]) -> io::Result<()> {
    let mut reply = Aggregate::new(out, b'*');
    for row in rows {
        reply.header(4)?;
        reply.bytes(&row.id)?;
        reply.bytes(&row.consumer)?;
        int(reply.out, row.idle_ms);
        int(reply.out, row.deliveries.min(i64::MAX as u64) as i64);
    }
    reply.finish(rows.len())
}

fn pending_summary_bound(page: &PendingSummary, limits: ReplyLimits) -> io::Result<usize> {
    let bytes = page
        .consumers
        .iter()
        .fold(160usize, |n, (name, _)| n.saturating_add(name.len() + 48));
    if page.consumers.len() * 3 + 5 > limits.nodes
        || bytes > limits.frame_bytes
        || page
            .consumers
            .iter()
            .any(|(name, _)| name.len() > limits.value_bytes)
    {
        return Err(invalid("ERR command reply exceeds budget"));
    }
    Ok(bytes)
}

fn pending_range_bound(rows: &[PendingEntry], limits: ReplyLimits) -> io::Result<usize> {
    let bytes = rows.iter().fold(8usize, |n, row| {
        n.saturating_add(row.id.len() + row.consumer.len() + 80)
    });
    if rows.len().saturating_mul(5).saturating_add(1) > limits.nodes
        || bytes > limits.frame_bytes
        || rows
            .iter()
            .any(|row| row.consumer.len() > limits.value_bytes || row.id.len() > limits.value_bytes)
    {
        return Err(invalid("ERR command reply exceeds budget"));
    }
    Ok(bytes)
}
