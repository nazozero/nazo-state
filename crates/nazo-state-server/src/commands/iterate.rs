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
}

#[cfg(feature = "lua")]
impl ScanPage {
    pub(crate) fn push(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.spans.len() >= crate::script_budget::SCRIPT_ITEMS - 4
            || bytes.len() > crate::script_budget::SCRIPT_VALUE_BYTES
            || self
                .bound
                .saturating_add(bytes.len() + resp::decimal_digits(bytes.len()) + 5)
                > crate::script_budget::SCRIPT_FRAME_BYTES - 64
        {
            return Err(invalid("ERR script command reply exceeds budget"));
        }
        self.bound += bytes.len() + resp::decimal_digits(bytes.len()) + 5;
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
fn charge_sample(script: bool, seen: usize, copied: &mut usize, bytes: usize) -> io::Result<()> {
    if script {
        *copied = copied.saturating_add(bytes);
        if seen > crate::script_budget::SCRIPT_COLLECTION_WORK
            || *copied > crate::script_budget::SCRIPT_VALUE_BYTES
        {
            return Err(invalid("ERR script random selection exceeds work budget"));
        }
    }
    Ok(())
}

fn check_count(script: bool, population: usize, requested: i64, width: usize) -> io::Result<()> {
    if script && population != 0 {
        let count = if requested < 0 {
            requested.unsigned_abs()
        } else {
            (requested as u64).min(population as u64)
        };
        if count.saturating_mul(width as u64) >= crate::script_budget::SCRIPT_ITEMS as u64 {
            return Err(invalid("ERR script command reply exceeds budget"));
        }
    }
    Ok(())
}

pub(super) fn run(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    mut exec: NativeExecution<'_>,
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
        if name == b"HRANDFIELD" {
            db.hpurge_expired(a.at(1))?;
        } else if name == b"SRANDMEMBER" {
            db.spurge_expired(a.at(1))?;
        }
        let mut rng = Random::new();
        if name == b"SPOP" {
            let take = usize::try_from(requested)
                .map_err(|_| invalid("ERR value is out of range, must be positive"))?;
            let mut budget = exec
                .budget
                .script()
                .then_some(nazo_state::native::SetPopBudget {
                    max_items: crate::script_budget::SCRIPT_ITEMS - 1,
                    max_input_bytes: crate::script_budget::SCRIPT_VALUE_BYTES,
                    max_work: crate::script_budget::SCRIPT_COLLECTION_WORK,
                    remaining_bytes: if n == 2 {
                        crate::script_budget::SCRIPT_VALUE_BYTES
                    } else {
                        crate::script_budget::SCRIPT_FRAME_BYTES
                            - 32 * crate::script_budget::SCRIPT_ITEMS
                    },
                });
            let values =
                db.spop_count_bounded(a.at(1), take, |limit| rng.next(limit), budget.as_mut())?;
            if n == 2 {
                super::scalar_item(&mut exec.sink, out, values.first().map(Vec::as_slice), ver);
            } else if exec.budget.script() {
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
            let values = if exec.budget.script() {
                let mut rows = Vec::new();
                let mut copied = 0;
                db.visit_smembers(a.at(1), |m| {
                    charge_sample(true, rows.len() + 1, &mut copied, m.len())?;
                    rows.push(m.to_vec());
                    Ok(())
                })?;
                rows
            } else {
                db.smembers(a.at(1))?
            };
            check_count(exec.budget.script(), values.len(), requested, 1)?;
            let selection = indices(values.len(), requested, &mut rng)?;
            if n == 2 {
                super::scalar_item(
                    &mut exec.sink,
                    out,
                    selection.first().map(|&i| values[i].as_slice()),
                    ver,
                );
            } else if exec.budget.script() {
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
            // Reservoir sampling keeps only the requested rows under the
            // read guard. Never copy values unless WITHVALUES was requested.
            let limit = if requested.unsigned_abs() <= resp::MAX_FRAME as u64 / 5 {
                requested.unsigned_abs() as usize
            } else {
                0
            };
            let mut values = Vec::new();
            let mut seen = 0usize;
            let mut copied = 0usize;
            db.visit_hgetall(a.at(1), |k, v| {
                seen += 1;
                check_count(
                    exec.budget.script(),
                    seen,
                    requested,
                    if extra {
                        if ver == RespVersion::Resp3 { 3 } else { 2 }
                    } else {
                        1
                    },
                )?;
                charge_sample(exec.budget.script(), seen, &mut copied, 0)?;
                let i = if seen <= limit {
                    seen - 1
                } else {
                    rng.next(seen)
                };
                if i < limit {
                    charge_sample(
                        exec.budget.script(),
                        seen,
                        &mut copied,
                        k.len().saturating_add(if extra { v.len() } else { 0 }),
                    )?;
                    let pair = (k.to_vec(), if extra { v.to_vec() } else { Vec::new() });
                    if i == values.len() {
                        values.push(pair);
                    } else {
                        values[i] = pair;
                    }
                }
                Ok(())
            })?;
            let mut selection = indices(
                if requested < 0 { seen } else { values.len() },
                requested,
                &mut rng,
            )?;
            if requested < 0 && seen > values.len() {
                // With replacement, the equality pattern is that of draws
                // from the *full* population. Assign each distinct draw a
                // different randomly ordered member of the uniform sample.
                let mut order = indices(values.len(), limit as i64, &mut rng)?.into_iter();
                let mut slots = std::collections::HashMap::new();
                for slot in &mut selection {
                    *slot = *slots.entry(*slot).or_insert_with(|| order.next().unwrap());
                }
            }
            if n == 2 {
                super::scalar_item(
                    &mut exec.sink,
                    out,
                    selection.first().map(|&i| values[i].0.as_slice()),
                    ver,
                );
            } else if exec.budget.script() {
                #[cfg(feature = "lua")]
                if extra && ver == RespVersion::Resp3 {
                    let pairs: Vec<_> = selection
                        .iter()
                        .map(|&i| (values[i].0.as_slice(), values[i].1.as_slice()))
                        .collect();
                    let bound = pairs
                        .iter()
                        .try_fold(8usize, |n, (field, value)| {
                            n.checked_add(field.len() + value.len() + 64)
                        })
                        .filter(|&n| n <= crate::script_budget::SCRIPT_FRAME_BYTES)
                        .ok_or_else(|| invalid("ERR script command reply exceeds budget"))?;
                    exec.sink.as_deref_mut().expect("native reply sink")(
                        out,
                        crate::engine::ReadReply::HashPairs(&HashPairs {
                            rows: &pairs,
                            bound,
                        }),
                    );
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
            let values = if exec.budget.script() {
                let mut rows = Vec::new();
                let mut copied = 0;
                db.visit_zrange(a.at(1), 0, -1, |m, score| {
                    charge_sample(true, rows.len() + 1, &mut copied, m.len())?;
                    rows.push((m.to_vec(), score));
                    Ok(())
                })?;
                rows
            } else {
                db.zrange_withscores(a.at(1), 0, -1)?
            };
            check_count(
                exec.budget.script(),
                values.len(),
                requested,
                if extra {
                    if ver == RespVersion::Resp3 { 3 } else { 2 }
                } else {
                    1
                },
            )?;
            let selection = indices(values.len(), requested, &mut rng)?;
            if n == 2 {
                super::scalar_item(
                    &mut exec.sink,
                    out,
                    selection.first().map(|&i| values[i].0.as_slice()),
                    ver,
                );
            } else if exec.budget.script() {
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
                        return Err(invalid("ERR script command reply exceeds budget"));
                    }
                    exec.sink.as_deref_mut().expect("native reply sink")(
                        out,
                        crate::engine::ReadReply::BorrowedScores(&scores),
                    );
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
    let mut page = exec.sink.is_some().then(ScanPage::default);
    let mut returned = 0;
    let mut position = 0usize;
    let stop = cursor.saturating_add(limit);
    let mut emit = |k: &[u8], v: &[u8]| {
        let i = position;
        position += 1;
        if exec.budget.script() && position > crate::script_budget::SCRIPT_COLLECTION_WORK {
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
