//! Distributed FT.SEARCH. Shards retain their native scoring and
//! loaders; the coordinator owns only bounded candidates and rendered rows.
#[cfg(feature = "cluster")]
use super::{Budget, Coordinator, Outcome, Progress, Waiters};
#[cfg(feature = "cluster")]
use crate::resp_codec::{self, Frame};
#[cfg(feature = "cluster")]
use crate::{engine::Engine, resp::Args};
use crate::{resp, resp_codec::RespVersion};
#[cfg(feature = "cluster")]
use nazo_state::native::search::expression::DualValue;
use nazo_state::native::search::expression::Value;
use std::{io, time::Instant};

#[cfg(feature = "cluster")]
use std::{borrow::Cow, cmp::Ordering, ops::Range, sync::Mutex, time::Duration};

#[cfg(feature = "cluster")]
pub(crate) const LOCAL: &[u8] = b"_FT._QUERY";
#[cfg(feature = "cluster")]
pub(crate) fn command(name: &[u8]) -> bool {
    name.eq_ignore_ascii_case(b"FT.SEARCH") || name.eq_ignore_ascii_case(b"FT.AGGREGATE")
}

#[derive(Clone, Copy)]
pub(crate) struct Shape {
    pub(crate) no_content: bool,
    pub(crate) with_scores: bool,
    pub(crate) with_payloads: bool,
    pub(crate) with_sortkeys: bool,
    pub(crate) expand: bool,
}
#[cfg(feature = "cluster")]
pub(crate) struct Plan {
    pub(crate) version: RespVersion,
    pub(crate) shape: Shape,
    pub(crate) offset: usize,
    pub(crate) limit: usize,
    pub(crate) max_results: usize,
    pub(crate) sort_desc: Option<bool>,
    pub(crate) k: Option<usize>,
    pub(crate) sort_distance: bool,
}
#[cfg(feature = "cluster")]
pub(crate) struct Hit {
    pub(crate) name: Vec<u8>,
    pub(crate) score: f64,
    pub(crate) sort: Option<Value<'static>>,
    pub(crate) body: Range<usize>,
}
#[derive(Default)]
pub(crate) struct Batch {
    pub(crate) total: usize,
    pub(crate) prefix_limited: bool,
    pub(crate) timed_out: bool,
    pub(crate) deadline: Option<Instant>,
    #[cfg(feature = "cluster")]
    pub(crate) hits: Vec<Hit>,
    // Only KNN with a separate final ranking requires two independent keys.
    // Ordinary searches and explicit distance sorts carry no extra column.
    #[cfg(feature = "cluster")]
    pub(crate) distances: Vec<f64>,
    #[cfg(feature = "cluster")]
    pub(crate) wire: Vec<u8>,
}
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_owned())
}
fn array(out: &mut Vec<u8>, count: usize) {
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', count as i64));
}
fn bulk(out: &mut Vec<u8>, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() > resp::MAX_BULK || bytes.len() > resp::MAX_FRAME.saturating_sub(out.len()) {
        return Err(invalid("ERR search reply exceeds service limit"));
    }
    resp::bulk(out, Some(bytes));
    Ok(())
}
fn space(out: &[u8]) -> io::Result<()> {
    if out.len() > resp::MAX_BULK {
        Err(invalid("ERR search reply exceeds service limit"))
    } else {
        Ok(())
    }
}

impl Shape {
    pub(crate) fn header(
        &self,
        out: &mut impl crate::search::projection::Sink,
        version: RespVersion,
        count: usize,
        total: usize,
    ) {
        if version == RespVersion::Resp3 {
            out.aggregate(b'%', 5);
            out.text(b'+', b"attributes");
            out.aggregate(b'*', 0);
            out.text(b'+', b"format");
            out.text(b'+', if self.expand { b"EXPAND" } else { b"STRING" });
            out.text(b'+', b"results");
            out.aggregate(b'*', count);
        } else {
            out.aggregate(
                b'*',
                1 + count
                    * ((if self.no_content { 1 } else { 2 })
                        + usize::from(self.with_scores)
                        + usize::from(self.with_payloads)
                        + usize::from(self.with_sortkeys)),
            );
            out.integer(total as i64);
        }
    }
    pub(crate) fn footer(
        out: &mut impl crate::search::projection::Sink,
        version: RespVersion,
        total: usize,
        prefix_limited: bool,
        timed_out: bool,
    ) {
        if version == RespVersion::Resp3 {
            out.text(b'+', b"total_results");
            out.integer(total as i64);
            out.text(b'+', b"warning");
            out.aggregate(b'*', usize::from(prefix_limited) + usize::from(timed_out));
            if timed_out {
                out.text(b'+', b"Timeout limit was reached");
            }
            if prefix_limited {
                out.text(b'+', b"Max prefix expansions limit was reached");
            }
        }
    }
}

#[cfg(feature = "cluster")]
fn compare(a: &Hit, b: &Hit, desc: Option<bool>) -> io::Result<Ordering> {
    let Some(desc) = desc else {
        return Ok(b
            .score
            .total_cmp(&a.score)
            .then_with(|| a.name.cmp(&b.name)));
    };
    let ordering = match (&a.sort, &b.sort) {
        (None, Some(_)) => return Ok(Ordering::Greater),
        (Some(_), None) => return Ok(Ordering::Less),
        (None, None) => Ordering::Equal,
        (Some(a), Some(b)) => a.sort_compare(b)?,
    }
    .then_with(|| a.name.cmp(&b.name));
    Ok(if desc { ordering.reverse() } else { ordering })
}
#[cfg(feature = "cluster")]
impl Plan {
    fn render(&self, batches: &[Batch]) -> io::Result<Vec<u8>> {
        let mut candidates = batches
            .iter()
            .enumerate()
            .flat_map(|(batch, values)| (0..values.hits.len()).map(move |hit| (batch, hit)))
            .collect::<Vec<_>>();
        // Local indexes have already selected their nearest K. If the
        // requested order is a different score or field, first select the
        // global nearest K, breaking equal distances by key. A distance
        // SORTBY ranks the union of local neighbours directly (even DESC).
        if let Some(k) = self.k
            && !self.sort_distance
        {
            if batches
                .iter()
                .any(|batch| batch.distances.len() != batch.hits.len())
            {
                return Err(invalid("ERR missing Search neighbour distance"));
            }
            if candidates.len() > k {
                candidates.select_nth_unstable_by(k, |&(ab, ah), &(bb, bh)| {
                    batches[ab].distances[ah]
                        .total_cmp(&batches[bb].distances[bh])
                        .then_with(|| batches[ab].hits[ah].name.cmp(&batches[bb].hits[bh].name))
                });
                candidates.truncate(k);
            }
        }
        let mut failure = None;
        candidates.sort_by(|&(ab, ah), &(bb, bh)| {
            compare(&batches[ab].hits[ah], &batches[bb].hits[bh], self.sort_desc).unwrap_or_else(
                |error| {
                    failure.get_or_insert(error);
                    Ordering::Equal
                },
            )
        });
        if let Some(error) = failure {
            return Err(error);
        }
        let total = if let Some(k) = self.k {
            candidates.truncate(k);
            candidates.len()
        } else {
            batches
                .iter()
                .try_fold(0usize, |total, batch| total.checked_add(batch.total))
                .ok_or_else(|| invalid("ERR Search result count exceeds service limit"))?
        };
        let selected = candidates
            .into_iter()
            .take(self.max_results)
            .skip(self.offset)
            .take(self.limit)
            .collect::<Vec<_>>();
        let mut out = Vec::new();
        self.shape
            .header(&mut out, self.version, selected.len(), total);
        for (batch, hit) in selected {
            let batch = &batches[batch];
            let raw = &batch.wire[batch.hits[hit].body.clone()];
            if raw.len() > resp::MAX_FRAME.saturating_sub(out.len()) {
                return Err(invalid("ERR search reply exceeds service limit"));
            }
            out.extend_from_slice(raw);
        }
        Shape::footer(
            &mut out,
            self.version,
            total,
            batches.iter().any(|batch| batch.prefix_limited),
            batches.iter().any(|batch| batch.timed_out),
        );
        if out.len() > resp::MAX_FRAME {
            return Err(invalid("ERR search reply exceeds service limit"));
        }
        Ok(out)
    }
}

#[cfg(feature = "cluster")]
impl Batch {
    pub(crate) fn encode(&self, out: &mut Vec<u8>) -> io::Result<()> {
        array(out, 3);
        resp::int(out, self.total as i64);
        resp::int(
            out,
            i64::from(self.prefix_limited) | (i64::from(self.timed_out) << 1),
        );
        array(out, self.hits.len());
        for (index, hit) in self.hits.iter().enumerate() {
            let distance = self.distances.get(index);
            array(out, 4 + usize::from(distance.is_some()));
            bulk(out, &hit.name)?;
            bulk(out, &hit.score.to_bits().to_le_bytes())?;
            if let Some(value) = &hit.sort {
                encode_value(value, out)?;
            } else {
                out.extend_from_slice(resp::NIL);
            }
            let body = self
                .wire
                .get(hit.body.clone())
                .ok_or_else(|| invalid("ERR invalid Search row span"))?;
            if body.len() > resp::MAX_FRAME.saturating_sub(out.len()).saturating_sub(32) {
                return Err(invalid("ERR search reply exceeds service limit"));
            }
            bulk(out, body)?;
            if let Some(distance) = distance {
                bulk(out, &distance.to_le_bytes())?;
            }
            space(out)?;
        }
        Ok(())
    }
    fn decode(wire: Vec<u8>) -> io::Result<Self> {
        let mut decoder = resp_codec::Decoder::default();
        let Some((Frame::Array(mut fields), length)) = decoder
            .decode(&wire, RespVersion::Resp2, super::transport::limits())
            .map_err(io::Error::other)?
        else {
            return Err(invalid("ERR invalid Search shard candidates"));
        };
        if length != wire.len() || fields.len() != 3 {
            return Err(invalid("ERR invalid Search shard candidates"));
        }
        let (Frame::Array(rows), Frame::Integer(flags), Frame::Integer(total)) = (
            fields.pop().unwrap(),
            fields.pop().unwrap(),
            fields.pop().unwrap(),
        ) else {
            return Err(invalid("ERR invalid Search shard metadata"));
        };
        let total =
            usize::try_from(total).map_err(|_| invalid("ERR invalid Search shard count"))?;
        let mut hits = Vec::with_capacity(rows.len());
        let mut distances = Vec::new();
        for row in rows {
            let Frame::Array(mut values) = row else {
                return Err(invalid("ERR invalid Search shard row"));
            };
            if values.len() == 5 {
                let Frame::Bulk(raw) = values.pop().unwrap() else {
                    return Err(invalid("ERR invalid Search neighbour distance"));
                };
                distances
                    .push(f64::from_le_bytes(raw.try_into().map_err(|_| {
                        invalid("ERR invalid Search neighbour distance")
                    })?));
            }
            if values.len() != 4 {
                return Err(invalid("ERR invalid Search shard row"));
            }
            let Frame::Bulk(body) = values.pop().unwrap() else {
                return Err(invalid("ERR invalid Search row body"));
            };
            let sort = match values.pop().unwrap() {
                Frame::NullBulk => None,
                value => Some(decode_value(value)?),
            };
            let Frame::Bulk(score) = values.pop().unwrap() else {
                return Err(invalid("ERR invalid Search score"));
            };
            let score = f64::from_bits(u64::from_le_bytes(
                score
                    .try_into()
                    .map_err(|_| invalid("ERR invalid Search score"))?,
            ));
            let Frame::Bulk(name) = values.pop().unwrap() else {
                return Err(invalid("ERR invalid Search result key"));
            };
            // Decoder slices belong to this single owned frame. Keep ranges
            // rather than copying each result body into a separate allocation.
            let start = body.as_ptr() as usize - wire.as_ptr() as usize;
            hits.push(Hit {
                name: name.to_vec(),
                score,
                sort,
                body: start..start + body.len(),
            });
        }
        Ok(Self {
            total,
            prefix_limited: flags & 1 != 0,
            timed_out: flags & 2 != 0,
            deadline: None,
            hits,
            distances,
            wire,
        })
    }
}

// Typed sort values preserve the existing native comparator, including JSON
// projections. This is a transient RPC value, never a storage/log format.
pub(crate) fn encode_value(value: &Value<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    array(out, 2);
    let tag = match value {
        Value::Number(_) => 0,
        Value::Bytes(_) => 1,
        Value::Array(_) => 2,
        Value::Map(_) => 3,
        Value::Dual(_) => 4,
        Value::Null => 5,
        Value::Missing => 6,
    };
    resp::int(out, tag);
    match value {
        Value::Number(number) => bulk(out, &number.to_bits().to_le_bytes())?,
        Value::Bytes(bytes) => bulk(out, bytes)?,
        Value::Array(values) => {
            array(out, values.len());
            for value in values {
                encode_value(value, out)?;
            }
        }
        Value::Map(values) => {
            array(out, values.len());
            for (key, value) in values {
                array(out, 2);
                bulk(out, key)?;
                encode_value(value, out)?;
            }
        }
        Value::Dual(value) => {
            array(out, 3);
            encode_value(&value.value, out)?;
            bulk(out, &value.rendered)?;
            resp::int(out, i64::from(value.render_first));
        }
        Value::Null | Value::Missing => out.extend_from_slice(resp::NIL),
    }
    space(out)
}
#[cfg(feature = "cluster")]
pub(crate) fn decode_value(frame: Frame<'_>) -> io::Result<Value<'static>> {
    let bad = || invalid("ERR invalid Search sort value");
    let Frame::Array(mut pair) = frame else {
        return Err(bad());
    };
    if pair.len() != 2 {
        return Err(bad());
    }
    let value = pair.pop().unwrap();
    let Frame::Integer(tag) = pair.pop().unwrap() else {
        return Err(bad());
    };
    Ok(match (tag, value) {
        (0, Frame::Bulk(raw)) => Value::Number(f64::from_bits(u64::from_le_bytes(
            raw.try_into().map_err(|_| bad())?,
        ))),
        (1, Frame::Bulk(raw)) => Value::Bytes(Cow::Owned(raw.to_vec())),
        (2, Frame::Array(values)) => Value::Array(
            values
                .into_iter()
                .map(decode_value)
                .collect::<io::Result<_>>()?,
        ),
        (3, Frame::Array(values)) => Value::Map(
            values
                .into_iter()
                .map(|value| {
                    let Frame::Array(mut pair) = value else {
                        return Err(bad());
                    };
                    if pair.len() != 2 {
                        return Err(bad());
                    }
                    let value = decode_value(pair.pop().unwrap())?;
                    let Frame::Bulk(key) = pair.pop().unwrap() else {
                        return Err(bad());
                    };
                    Ok((key.to_vec(), value))
                })
                .collect::<io::Result<_>>()?,
        ),
        (4, Frame::Array(mut values)) if values.len() == 3 => {
            let (Frame::Integer(render_first), Frame::Bulk(rendered)) =
                (values.pop().unwrap(), values.pop().unwrap())
            else {
                return Err(bad());
            };
            Value::Dual(Box::new(DualValue {
                value: decode_value(values.pop().unwrap())?,
                rendered: Cow::Owned(rendered.to_vec()),
                render_first: render_first != 0,
            }))
        }
        (5, Frame::NullBulk) => Value::Null,
        (6, Frame::NullBulk) => Value::Missing,
        _ => return Err(bad()),
    })
}

#[cfg(feature = "cluster")]
pub(crate) fn local_args(args: Args<'_>) -> Option<(RespVersion, u64, Args<'_>)> {
    if !args.at(0).eq_ignore_ascii_case(LOCAL) || args.len() < 7 || !command(args.at(4)) {
        return None;
    }
    let version = match args.at(2) {
        b"2" => RespVersion::Resp2,
        b"3" => RespVersion::Resp3,
        _ => return None,
    };
    let milliseconds = std::str::from_utf8(args.at(3)).ok()?.parse::<u64>().ok()?;
    Some((version, milliseconds, args.skip(4)))
}

#[cfg(feature = "cluster")]
pub(crate) fn local(
    db: &impl Engine,
    database: u64,
    args: Args<'_>,
    version: RespVersion,
    milliseconds: u64,
    waiters: &Waiters,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let deadline = Instant::now().checked_add(Duration::from_millis(
        milliseconds.min(super::DEADLINE.as_millis() as u64),
    ));
    let mut batch = Batch {
        deadline,
        ..Default::default()
    };
    let mut result = super::local_execution(db, waiters, |reply| {
        match crate::search::run_shard(
            db,
            nazo_state::DatabaseId(database),
            args,
            version,
            &waiters.search,
            reply,
            #[cfg(feature = "replication")]
            &waiters.primary,
            &mut batch,
        ) {
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                reply.clear();
                resp::error(reply, super::TIMEOUT);
                Ok(())
            }
            result => result,
        }
    })?;
    if !args.at(0).eq_ignore_ascii_case(b"FT.AGGREGATE") {
        finish_batch(&mut result, &mut batch);
    }
    result.encode(out);
    Ok(())
}

#[cfg(feature = "cluster")]
fn finish_batch(result: &mut Outcome, batch: &mut Batch) {
    if result.reply.first() == Some(&b'-') {
        return;
    }
    batch.wire = std::mem::take(&mut result.reply);
    if let Err(error) = batch.encode(&mut result.reply) {
        result.reply.clear();
        crate::search::error_reply(&mut result.reply, &error);
    }
}

#[cfg(feature = "cluster")]
enum Merge {
    Search(Plan),
    Aggregate(Box<crate::search::distributed::Plan>),
}
#[cfg(feature = "cluster")]
pub(crate) fn run(
    db: &impl Engine,
    shared: &Waiters,
    args: Args<'_>,
    version: RespVersion,
    caller: &[u8],
    hard_deadline: Instant,
    progress: &Mutex<Progress>,
) -> Outcome {
    let mut outcome = Outcome::default();
    let run = || -> io::Result<Vec<u8>> {
        let mut plan = if args.at(0).eq_ignore_ascii_case(b"FT.AGGREGATE") {
            Merge::Aggregate(Box::new(crate::search::distributed::Plan::new(
                &shared.search,
                db,
                args,
            )?))
        } else {
            Merge::Search(shared.search.query_plan(db, args, version)?)
        };
        let coordinator: &Coordinator = &shared.search_cluster;
        let topology = coordinator.topology();
        if topology.shards.is_empty() {
            return Err(invalid(
                "SEARCH_SLOTS_UNAVAIL Search cluster has no serving shards",
            ));
        }
        // FT.SEARCH TIMEOUT is a shard execution budget. Queueing or network
        // latency does not consume it. The service RPC has its own upper bound.
        let deadline = hard_deadline;
        let mut batches = Vec::new();
        let mut budget = Budget::default();
        let protocol = if version == RespVersion::Resp3 {
            b"3".as_slice()
        } else {
            b"2"
        };
        for peers in topology.shards.chunks(4) {
            let milliseconds = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .max(1)
                .to_string();
            let mut command = vec![LOCAL, caller, protocol, milliseconds.as_bytes()];
            command.extend(args.tail(0));
            let replies = std::thread::scope(|scope| {
                let workers = peers
                    .iter()
                    .map(|peer| {
                        let command = &command;
                        let own = peer.id == topology.own;
                        scope.spawn(move || {
                            let raw = coordinator.call(peer, command, deadline)?;
                            let result = Outcome::decode(&raw)?;
                            if own {
                                progress.lock().unwrap().record_offset(result.offset);
                            }
                            Ok((raw.len(), result))
                        })
                    })
                    .collect::<Vec<_>>();
                workers
                    .into_iter()
                    .map(|worker| {
                        worker
                            .join()
                            .unwrap_or_else(|_| Err(io::Error::other("Search shard worker failed")))
                    })
                    .collect::<Vec<_>>()
            });
            for reply in replies {
                let (size, result) = match reply {
                    Ok(reply) => reply,
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                        ) =>
                    {
                        return Err(invalid("SEARCH_TIMEOUT Timeout limit was reached"));
                    }
                    Err(error) => return Err(error),
                };
                budget.charge(size)?;
                if result.reply.first() == Some(&b'-') {
                    let message = result
                        .reply
                        .strip_prefix(b"-")
                        .unwrap()
                        .strip_suffix(b"\r\n")
                        .unwrap_or(&result.reply);
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        String::from_utf8_lossy(message).into_owned(),
                    ));
                }
                match &mut plan {
                    Merge::Search(_) => batches.push(Batch::decode(result.reply)?),
                    Merge::Aggregate(aggregate) => aggregate.append(&result.reply)?,
                }
            }
        }
        if coordinator.topology() != topology {
            return Err(invalid(
                "SEARCH_SLOTS_UNAVAIL Search cluster topology changed",
            ));
        }
        match plan {
            Merge::Search(search) => search.render(&batches),
            Merge::Aggregate(aggregate) => aggregate.render(&shared.search, db, args, version),
        }
    };
    match run() {
        Ok(reply) => outcome.reply = reply,
        Err(error) => crate::search::error_reply(&mut outcome.reply, &error),
    }
    outcome.offset = progress.lock().unwrap().own_offset;
    outcome
}

#[cfg(all(test, feature = "cluster"))]
#[path = "../../tests/unit/search_cluster/query/tests.rs"]
mod tests;
