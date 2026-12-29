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
// Keep only the requested rows under the read guard. Copy a value only
// when the row enters the reservoir and the reply needs it.
struct Sample<T> {
    rows: Vec<(Vec<u8>, T)>,
    seen: usize,
    limit: usize,
    requested: i64,
    rng: Random,
}
impl<T> Sample<T> {
    fn new(requested: i64, rng: Random) -> Self {
        let limit = if requested.unsigned_abs() <= resp::MAX_FRAME as u64 / 5 {
            requested.unsigned_abs() as usize
        } else {
            0
        };
        Self {
            rows: Vec::new(),
            seen: 0,
            limit,
            requested,
            rng,
        }
    }
    fn consider(&mut self, key: &[u8], value: impl FnOnce() -> T) {
        self.seen += 1;
        if self.seen <= self.limit {
            self.rows.push((key.to_vec(), value()));
        } else {
            let i = self.rng.next(self.seen);
            if i < self.limit {
                let slot = &mut self.rows[i];
                slot.0.clear();
                slot.0.extend_from_slice(key);
                slot.1 = value();
            }
        }
    }
    fn emit(
        mut self,
        out: &mut Vec<u8>,
        ver: RespVersion,
        single: bool,
        extra: bool,
        encode: impl Fn(&mut Vec<u8>, &T),
    ) -> io::Result<()> {
        if single {
            item(out, self.rows.first().map(|row| row.0.as_slice()), ver);
            return Ok(());
        }
        let mut selection = indices(
            if self.requested < 0 {
                self.seen
            } else {
                self.rows.len()
            },
            self.requested,
            &mut self.rng,
        )?;
        if self.requested < 0 && self.seen > self.rows.len() {
            // With replacement, reproduce the equality pattern of draws
            // from the full population by mapping distinct draws to slots.
            let mut order = indices(self.rows.len(), self.limit as i64, &mut self.rng)?.into_iter();
            let mut slots = std::collections::HashMap::new();
            for slot in &mut selection {
                *slot = *slots.entry(*slot).or_insert_with(|| order.next().unwrap());
            }
        }
        let rows = selection.into_iter().map(|i| {
            let (key, value) = &self.rows[i];
            (key.as_slice(), value)
        });
        super::emit_members(out, rows, extra, ver, encode);
        Ok(())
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
            if requested < 0 {
                return Err(invalid("ERR value is out of range, must be positive"));
            }
            let take = super::count_limit(requested);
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
            let mut sample = Sample::new(requested, rng);
            db.visit_smembers(a.at(1), |key| {
                sample.consider(key, || ());
                Ok(())
            })?;
            sample.emit(out, ver, n == 2, false, |_, _| {})?;
        } else if name == b"HRANDFIELD" {
            let mut sample = Sample::new(requested, rng);
            db.visit_hgetall(a.at(1), |key, value| {
                sample.consider(key, || if extra { value.to_vec() } else { Vec::new() });
                Ok(())
            })?;
            sample.emit(out, ver, n == 2, extra, |out, v| {
                bulk(out, Some(v));
            })?;
        } else {
            let mut sample = Sample::new(requested, rng);
            db.visit_zrange(a.at(1), 0, -1, |key, value| {
                sample.consider(key, || value);
                Ok(())
            })?;
            sample.emit(out, ver, n == 2, extra, |out, score| {
                float(out, *score, ver)
            })?;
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
    let cursor = super::parse_limit(a.at(2)).map_err(|_| invalid("ERR invalid cursor"))?;
    let mut limit = 10usize;
    let mut pattern = None;
    let mut values = true;
    let mut opts = a.tail(3);
    while let Some(opt) = opts.next() {
        if name == b"HSCAN" && opt.eq_ignore_ascii_case(b"NOVALUES") {
            values = false
        } else if opt.eq_ignore_ascii_case(b"COUNT") {
            limit = super::parse_limit(opts.next().ok_or_else(|| invalid("ERR syntax error"))?)?;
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
    // For ZSCAN the rank index skips the prefix. Include one extra
    // element to distinguish the final page from a full intermediate page.
    let mut position = if name == b"ZSCAN" { cursor } else { 0 };
    let stop = cursor.saturating_add(limit);
    let mut emit = |k: &[u8], v: &[u8], score: Option<f64>| {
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
        if let Some(score) = score {
            bulk(&mut payload, Some(score.to_string().as_bytes()));
            returned += 1;
        } else if name == b"HSCAN" && values {
            bulk(&mut payload, Some(v));
            returned += 1;
        }
        if payload.len() > resp::MAX_FRAME - 64 {
            return Err(invalid("ERR response exceeds configured limit"));
        }
        Ok(())
    };
    if name == b"HSCAN" {
        db.visit_hgetall(a.at(1), |k, v| emit(k, v, None))?;
    } else if name == b"ZSCAN" {
        db.visit_zrange(
            a.at(1),
            i64::try_from(cursor).unwrap_or(i64::MAX),
            i64::try_from(stop).unwrap_or(i64::MAX),
            |k, s| emit(k, &[], Some(s)),
        )?;
    } else {
        db.visit_smembers(a.at(1), |k| emit(k, &[], None))?;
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
