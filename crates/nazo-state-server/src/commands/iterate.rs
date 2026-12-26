use super::{
    Args, Instant, Native, NativeBackend, RespVersion, bulk, count, float, integer, invalid, io,
    item, resp,
};
use std::hash::BuildHasher;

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
pub(super) fn run(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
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
            let values = db.spop_count(a.at(1), take, |limit| rng.next(limit))?;
            if n == 2 {
                item(out, values.first().map(Vec::as_slice), ver)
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
            let values = db.smembers(a.at(1))?;
            let selection = indices(values.len(), requested, &mut rng)?;
            if n == 2 {
                item(out, selection.first().map(|&i| values[i].as_slice()), ver)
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
            db.visit_hgetall(a.at(1), |k, v| {
                seen += 1;
                let i = if seen <= limit {
                    seen - 1
                } else {
                    rng.next(seen)
                };
                if i < limit {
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
                item(out, selection.first().map(|&i| values[i].0.as_slice()), ver)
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
            let values = db.zrange_withscores(a.at(1), 0, -1)?;
            let selection = indices(values.len(), requested, &mut rng)?;
            if n == 2 {
                item(out, selection.first().map(|&i| values[i].0.as_slice()), ver)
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
    let pattern = pattern.map(nazo_state::ByteGlob::new);
    let mut payload = Vec::new();
    let mut returned = 0;
    let mut position = 0usize;
    let stop = cursor.saturating_add(limit);
    let mut emit = |k: &[u8], v: &[u8]| {
        let i = position;
        position += 1;
        if i < cursor
            || i >= stop
            || pattern
                .as_ref()
                .is_some_and(|p| !super::scan::member_matches(p, k))
        {
            return Ok(());
        }
        bulk(&mut payload, Some(k));
        returned += 1;
        if name != b"SSCAN" && values {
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
        for (m, s) in db.zrange_withscores(a.at(1), 0, -1)? {
            emit(&m, s.to_string().as_bytes())?;
        }
    } else {
        for m in db.smembers(a.at(1))? {
            emit(&m, &[])?;
        }
    }
    count(out, b'*', 2);
    bulk(
        out,
        Some(
            if stop >= position {
                b"0".to_vec()
            } else {
                stop.to_string().into_bytes()
            }
            .as_slice(),
        ),
    );
    count(out, b'*', returned);
    out.extend_from_slice(&payload);
    Ok(true)
}
