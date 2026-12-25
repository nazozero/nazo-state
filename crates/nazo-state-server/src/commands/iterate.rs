use super::{
    Args, Instant, Native, NativeBackend, NativeExecution, RespVersion, bulk, count, float,
    integer, invalid, io, resp,
};
use std::hash::BuildHasher;

#[cfg(feature = "lua")]
pub struct HashPairs<'a> {
    pub(crate) rows: &'a [(&'a [u8], &'a [u8])],
    pub(crate) bound: usize,
}

#[cfg(feature = "lua")]
#[derive(Default)]
pub struct ScanPage {
    pub(crate) cursor: String,
    bytes: Vec<u8>,
    spans: Vec<std::ops::Range<usize>>,
    bound: usize,
    limits: Option<super::ReplyLimits>,
}

#[cfg(feature = "lua")]
impl ScanPage {
    pub(crate) fn new(limits: Option<super::ReplyLimits>) -> Self {
        Self {
            limits,
            ..Default::default()
        }
    }
    pub(crate) fn push(&mut self, bytes: &[u8]) -> io::Result<()> {
        let wire = bytes
            .len()
            .saturating_add(resp::decimal_digits(bytes.len()) + 5);
        if self.limits.is_some_and(|limits| {
            self.spans.len() >= limits.nodes.saturating_sub(4)
                || bytes.len() > limits.value_bytes
                || self.bound.saturating_add(wire) > limits.frame_bytes.saturating_sub(64)
        }) {
            return Err(invalid("ERR command reply exceeds budget"));
        }
        self.bound += wire;
        let start = self.bytes.len();
        self.bytes.extend_from_slice(bytes);
        self.spans.push(start..self.bytes.len());
        Ok(())
    }
    pub(crate) fn wire_bound(&self) -> usize {
        64 + self.bound
    }
    pub(crate) fn items(&self) -> impl ExactSizeIterator<Item = &[u8]> {
        self.spans.iter().map(|span| &self.bytes[span.clone()])
    }
}

struct Random(u64);
impl Random {
    fn new() -> Self {
        Self(std::hash::RandomState::new().hash_one(Instant::now()) | 1)
    }
    fn next(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % (limit as u64)) as usize
    }
}
fn indices(len: usize, count: i64, rng: &mut Random) -> io::Result<Vec<usize>> {
    if count.unsigned_abs() > resp::MAX_FRAME as u64 / 5 {
        return Err(invalid("ERR response exceeds configured limit"));
    }
    if len == 0 {
        return Ok(Vec::new());
    }
    if count < 0 {
        Ok((0..count.unsigned_abs()).map(|_| rng.next(len)).collect())
    } else {
        let size = (count as usize).min(len);
        let mut indexes: Vec<usize> = (0..len).collect();
        for i in 0..size {
            let next = i + rng.next(len - i);
            indexes.swap(i, next)
        }
        indexes.truncate(size);
        Ok(indexes)
    }
}
#[derive(Clone, Copy)]
struct SampleLimits {
    work: usize,
    bytes: usize,
    items: usize,
}

type Sample<T> = (Vec<T>, Vec<usize>);

// All random reads sample the same way. A reservoir needs only the requested
// rows, even when the population is much larger. Bounds apply to real visits
// and copied bytes, while the ordinary visitor is monomorphized without them.
struct Reservoir<T> {
    values: Vec<T>,
    requested: i64,
    limit: usize,
    width: usize,
    seen: usize,
    copied: usize,
    limits: Option<SampleLimits>,
}
impl<T> Reservoir<T> {
    fn new(requested: i64, width: usize, limits: Option<SampleLimits>) -> Self {
        let limit = if requested.unsigned_abs() <= resp::MAX_FRAME as u64 / 5 {
            requested.unsigned_abs() as usize
        } else {
            0
        };
        Self {
            values: Vec::new(),
            requested,
            limit,
            width,
            seen: 0,
            copied: 0,
            limits,
        }
    }

    fn visit<const BOUNDED: bool>(
        &mut self,
        rng: &mut Random,
        bytes: usize,
        make: impl FnOnce() -> T,
    ) -> io::Result<()> {
        self.seen += 1;
        if BOUNDED {
            let limits = self.limits.expect("bounded sampling limits");
            let count = if self.requested < 0 {
                self.requested.unsigned_abs()
            } else {
                (self.requested as u64).min(self.seen as u64)
            };
            if count.saturating_mul(self.width as u64) > limits.items as u64 {
                return Err(invalid("ERR command reply exceeds budget"));
            }
            if self.seen > limits.work {
                return Err(invalid("ERR script random selection exceeds work budget"));
            }
        }
        let slot = if self.seen <= self.limit {
            self.seen - 1
        } else {
            rng.next(self.seen)
        };
        if slot < self.limit {
            if BOUNDED {
                self.copied = self.copied.saturating_add(bytes);
                if self.copied > self.limits.expect("bounded sampling limits").bytes {
                    return Err(invalid("ERR script random selection exceeds work budget"));
                }
            }
            let value = make();
            if slot == self.values.len() {
                self.values.push(value);
            } else {
                self.values[slot] = value;
            }
        }
        Ok(())
    }
    fn finish(self, rng: &mut Random) -> io::Result<Sample<T>> {
        let mut selection = indices(
            if self.requested < 0 {
                self.seen
            } else {
                self.values.len()
            },
            self.requested,
            rng,
        )?;
        if self.requested < 0 && self.seen > self.values.len() {
            // With replacement, preserve the equality pattern of draws from
            // the full population. Map distinct draws uniformly to the
            // distinct sampled rows, rather than sampling the reservoir with
            // replacement (which would exaggerate duplicate probability).
            let mut order = indices(self.values.len(), self.limit as i64, rng)?.into_iter();
            let mut slots = std::collections::HashMap::new();
            for slot in &mut selection {
                *slot = *slots.entry(*slot).or_insert_with(|| order.next().unwrap());
            }
        }
        Ok((self.values, selection))
    }
}

fn sample_set<const BOUNDED: bool>(
    db: &Native<impl NativeBackend>,
    key: &[u8],
    requested: i64,
    limits: Option<SampleLimits>,
    rng: &mut Random,
) -> io::Result<Sample<Vec<u8>>> {
    let mut sample = Reservoir::new(requested, 1, limits);
    db.visit_smembers(key, |member| {
        sample.visit::<BOUNDED>(rng, member.len(), || member.to_vec())
    })?;
    sample.finish(rng)
}

fn sample_hash<const BOUNDED: bool>(
    db: &Native<impl NativeBackend>,
    key: &[u8],
    requested: i64,
    width: usize,
    extra: bool,
    limits: Option<SampleLimits>,
    rng: &mut Random,
) -> io::Result<Sample<(Vec<u8>, Vec<u8>)>> {
    let mut sample = Reservoir::new(requested, width, limits);
    db.visit_hgetall(key, |field, value| {
        sample.visit::<BOUNDED>(
            rng,
            field
                .len()
                .saturating_add(if extra { value.len() } else { 0 }),
            || {
                (
                    field.to_vec(),
                    if extra { value.to_vec() } else { Vec::new() },
                )
            },
        )
    })?;
    sample.finish(rng)
}

fn sample_scores<const BOUNDED: bool>(
    db: &Native<impl NativeBackend>,
    key: &[u8],
    requested: i64,
    width: usize,
    limits: Option<SampleLimits>,
    rng: &mut Random,
) -> io::Result<Sample<(Vec<u8>, f64)>> {
    let mut sample = Reservoir::new(requested, width, limits);
    db.visit_zrange(key, 0, -1, |member, score| {
        sample.visit::<BOUNDED>(rng, member.len(), || (member.to_vec(), score))
    })?;
    sample.finish(rng)
}

pub(super) fn run(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    mut exec: NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    let n = a.len();
    if matches!(
        name,
        b"SRANDMEMBER" | b"SPOP" | b"HRANDFIELD" | b"ZRANDMEMBER"
    ) {
        let max = if name == b"SRANDMEMBER" || name == b"SPOP" {
            3
        } else {
            4
        };
        if n < 2 || n > max {
            resp::wrong_arity(out, name);
            return Ok(true);
        }
        let requested = a.get(2).map(integer::<i64>).transpose()?.unwrap_or(1);
        let extra = if n == 4 {
            if name == b"HRANDFIELD" && a.at(3).eq_ignore_ascii_case(b"WITHVALUES")
                || name == b"ZRANDMEMBER" && a.at(3).eq_ignore_ascii_case(b"WITHSCORES")
            {
                true
            } else {
                return Err(invalid("ERR syntax error"));
            }
        } else {
            false
        };
        let mut rng = Random::new();
        let reply_limits = exec.budget.reply_limits();
        let sample_limits = exec
            .budget
            .collection_work()
            .zip(reply_limits)
            .map(|(work, reply)| SampleLimits {
                work,
                bytes: reply.value_bytes,
                items: reply.nodes.saturating_sub(1),
            });
        // These two commands may physically reclaim expired members before
        // sampling. Their full stored cardinality is constant-time metadata;
        // reject an oversized scan before any reclamation. The same staged
        // row is used by the following native read, without an extra access
        // observation.
        if let Some(limits) = sample_limits {
            let _peek = nazo_state::AccessNoTouch::enter();
            let stored = if name == b"HRANDFIELD" {
                Some(db.hlen(a.at(1))?)
            } else if name == b"SRANDMEMBER" {
                Some(db.scard(a.at(1))?)
            } else {
                None
            };
            if stored.is_some_and(|count| count > limits.work) {
                return Err(invalid("ERR script random selection exceeds work budget"));
            }
        }
        if name == b"HRANDFIELD" {
            db.hpurge_expired(a.at(1))?;
        } else if name == b"SRANDMEMBER" {
            db.spurge_expired(a.at(1))?;
        }
        let width = if extra {
            if ver == RespVersion::Resp3 { 3 } else { 2 }
        } else {
            1
        };
        if name == b"SPOP" {
            let take = usize::try_from(requested)
                .map_err(|_| invalid("ERR value is out of range, must be positive"))?;
            let mut budget = sample_limits.zip(reply_limits).map(|(sample, reply)| {
                nazo_state::native::SetPopBudget {
                    max_items: sample.items,
                    max_input_bytes: sample.bytes,
                    max_work: sample.work,
                    remaining_bytes: if n == 2 {
                        reply.value_bytes
                    } else {
                        reply.frame_bytes.saturating_sub(32 * reply.nodes)
                    },
                }
            });
            let values = if let Some(budget) = budget.as_mut() {
                db.spop_count_bounded(a.at(1), take, |limit| rng.next(limit), budget)?
            } else {
                db.spop_count(a.at(1), take, |limit| rng.next(limit))?
            };
            if n == 2 {
                super::scalar_item(&mut exec.sink, out, values.first().map(Vec::as_slice), ver);
            } else if reply_limits.is_some() || exec.sink.is_some() {
                let values: Vec<_> = values.iter().map(|v| Some(v.as_slice())).collect();
                super::projected_items(&mut exec, out, &values, ver, true)?;
            } else {
                count(
                    out,
                    if ver == RespVersion::Resp3 {
                        b'~'
                    } else {
                        b'*'
                    },
                    values.len(),
                );
                for value in &values {
                    bulk(out, Some(value));
                }
            }
        } else if name == b"SRANDMEMBER" {
            let (values, selection) = if sample_limits.is_some() {
                sample_set::<true>(db, a.at(1), requested, sample_limits, &mut rng)?
            } else {
                sample_set::<false>(db, a.at(1), requested, None, &mut rng)?
            };
            if n == 2 {
                super::scalar_item(
                    &mut exec.sink,
                    out,
                    selection.first().map(|&i| values[i].as_slice()),
                    ver,
                );
            } else if reply_limits.is_some() || exec.sink.is_some() {
                let rows: Vec<_> = selection
                    .iter()
                    .map(|&i| Some(values[i].as_slice()))
                    .collect();
                super::projected_items(&mut exec, out, &rows, ver, false)?;
            } else {
                count(out, b'*', selection.len());
                for i in selection {
                    bulk(out, Some(&values[i]));
                }
            }
        } else if name == b"HRANDFIELD" {
            let (values, selection) = if sample_limits.is_some() {
                sample_hash::<true>(
                    db,
                    a.at(1),
                    requested,
                    width,
                    extra,
                    sample_limits,
                    &mut rng,
                )?
            } else {
                sample_hash::<false>(db, a.at(1), requested, width, extra, None, &mut rng)?
            };
            if n == 2 {
                super::scalar_item(
                    &mut exec.sink,
                    out,
                    selection.first().map(|&i| values[i].0.as_slice()),
                    ver,
                );
            } else if reply_limits.is_some() || exec.sink.is_some() {
                #[cfg(feature = "lua")]
                if extra && ver == RespVersion::Resp3 {
                    let pairs: Vec<_> = selection
                        .iter()
                        .map(|&i| (values[i].0.as_slice(), values[i].1.as_slice()))
                        .collect();
                    let max_frame =
                        reply_limits.map_or(resp::MAX_FRAME, |limits| limits.frame_bytes);
                    let bound = pairs
                        .iter()
                        .try_fold(8usize, |n, (field, value)| {
                            n.checked_add(field.len() + value.len() + 64)
                        })
                        .filter(|&n| n <= max_frame)
                        .ok_or_else(|| invalid("ERR command reply exceeds budget"))?;
                    if let Some(emit) = exec.sink.as_deref_mut() {
                        emit(
                            out,
                            crate::engine::ReadReply::HashPairs(&HashPairs {
                                rows: &pairs,
                                bound,
                            }),
                        );
                    } else {
                        count(out, b'*', pairs.len());
                        for (field, value) in pairs {
                            count(out, b'*', 2);
                            bulk(out, Some(field));
                            bulk(out, Some(value));
                        }
                    }
                    return Ok(true);
                }
                let rows: Vec<_> = selection
                    .iter()
                    .flat_map(|&i| {
                        std::iter::once(Some(values[i].0.as_slice()))
                            .chain(extra.then_some(Some(values[i].1.as_slice())))
                    })
                    .collect();
                super::projected_items(&mut exec, out, &rows, ver, false)?;
            } else {
                let nested = extra && ver == RespVersion::Resp3;
                count(
                    out,
                    b'*',
                    selection.len() * if extra && !nested { 2 } else { 1 },
                );
                for i in selection {
                    if nested {
                        count(out, b'*', 2)
                    }
                    bulk(out, Some(&values[i].0));
                    if extra {
                        bulk(out, Some(&values[i].1));
                    }
                }
            }
        } else {
            let (values, selection) = if sample_limits.is_some() {
                sample_scores::<true>(db, a.at(1), requested, width, sample_limits, &mut rng)?
            } else {
                sample_scores::<false>(db, a.at(1), requested, width, None, &mut rng)?
            };
            if n == 2 {
                super::scalar_item(
                    &mut exec.sink,
                    out,
                    selection.first().map(|&i| values[i].0.as_slice()),
                    ver,
                );
            } else if reply_limits.is_some() || exec.sink.is_some() {
                #[cfg(feature = "lua")]
                if extra {
                    let rows: Vec<_> = selection
                        .iter()
                        .map(|&i| (values[i].0.as_slice(), values[i].1))
                        .collect();
                    let scores = crate::engine::selection::BorrowedScores {
                        rows: &rows,
                        flat: ver == RespVersion::Resp2,
                    };
                    if exec
                        .budget
                        .reply_limits()
                        .is_some_and(|limits| scores.wire_bound(ver, limits).is_none())
                    {
                        return Err(invalid("ERR command reply exceeds budget"));
                    }
                    if let Some(emit) = exec.sink.as_deref_mut() {
                        emit(out, crate::engine::ReadReply::BorrowedScores(&scores));
                    } else {
                        scores.append(out, ver);
                    }
                    return Ok(true);
                }
                let rows: Vec<_> = selection
                    .iter()
                    .map(|&i| Some(values[i].0.as_slice()))
                    .collect();
                super::projected_items(&mut exec, out, &rows, ver, false)?;
            } else {
                let nested = extra && ver == RespVersion::Resp3;
                count(
                    out,
                    b'*',
                    selection.len() * if extra && !nested { 2 } else { 1 },
                );
                for i in selection {
                    if nested {
                        count(out, b'*', 2)
                    }
                    bulk(out, Some(&values[i].0));
                    if extra {
                        float(out, values[i].1, ver)
                    }
                }
            }
        }
        return Ok(true);
    }
    if !matches!(name, b"HSCAN" | b"SSCAN" | b"ZSCAN") {
        return Ok(false);
    }
    if n < 3 {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let cursor = integer::<usize>(a.at(2)).map_err(|_| invalid("ERR invalid cursor"))?;
    let mut limit = 10usize;
    let mut pattern = None;
    let mut values = true;
    let mut opts = a.tail(3);
    while let Some(opt) = opts.next() {
        if name == b"HSCAN" && opt.eq_ignore_ascii_case(b"NOVALUES") {
            values = false
        } else if opt.eq_ignore_ascii_case(b"COUNT") {
            limit = integer::<usize>(opts.next().ok_or_else(|| invalid("ERR syntax error"))?)
                .map_err(|_| invalid("ERR value is not an integer or out of range"))?;
            if limit == 0 {
                return Err(invalid("ERR syntax error"));
            }
        } else if opt.eq_ignore_ascii_case(b"MATCH") {
            pattern = Some(opts.next().ok_or_else(|| invalid("ERR syntax error"))?)
        } else {
            return Err(invalid("ERR syntax error"));
        }
    }
    let mut payload = Vec::new();
    #[cfg(feature = "lua")]
    let mut page = exec
        .sink
        .is_some()
        .then(|| ScanPage::new(exec.budget.reply_limits()));
    let mut returned = 0;
    let mut position = 0usize;
    let stop = cursor.saturating_add(limit);
    let mut emit = |k: &[u8], v: &[u8]| {
        let i = position;
        position += 1;
        if exec
            .budget
            .collection_work()
            .is_some_and(|work| position > work)
        {
            return Err(invalid("ERR script scan exceeds work budget"));
        }
        if i < cursor || i >= stop || pattern.is_some_and(|p| !super::scan::binary_matches(p, k)) {
            return Ok(());
        }
        let include_value = name != b"SSCAN" && values;
        #[cfg(feature = "lua")]
        if let Some(page) = page.as_mut() {
            page.push(k)?;
            if include_value {
                page.push(v)?;
            }
            return Ok(());
        }
        bulk(&mut payload, Some(k));
        returned += 1;
        if include_value {
            bulk(&mut payload, Some(v));
            returned += 1;
        }
        if payload.len() > resp::MAX_FRAME - 64 {
            return Err(invalid("ERR response exceeds configured limit"));
        }
        Ok(())
    };
    if name == b"HSCAN" {
        db.visit_hgetall(a.at(1), &mut emit)?;
    } else if name == b"ZSCAN" {
        db.visit_zrange(a.at(1), 0, -1, |m, s| emit(m, s.to_string().as_bytes()))?;
    } else {
        db.visit_smembers(a.at(1), |m| emit(m, &[]))?;
    }
    let cursor = if stop >= position { 0 } else { stop };
    #[cfg(feature = "lua")]
    if let Some(mut page) = page {
        page.cursor = cursor.to_string();
        exec.sink.as_deref_mut().expect("native reply sink")(
            out,
            crate::engine::ReadReply::Scan(&mut page),
        );
        return Ok(true);
    }
    let _ = &mut exec;
    count(out, b'*', 2);
    bulk(out, Some(cursor.to_string().as_bytes()));
    count(out, b'*', returned);
    out.extend_from_slice(&payload);
    Ok(true)
}

#[cfg(test)]
#[path = "../../tests/unit/commands/iterate.rs"]
mod tests;
