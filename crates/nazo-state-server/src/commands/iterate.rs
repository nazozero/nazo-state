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

// Share short keys in small blocks to avoid both per-key allocations and
// large reallocations. Width changes leave old packed bytes behind, so
// limit packed data to 1 MiB and keep long keys individually replaceable.
const BLOCK_BYTES: usize = 8 * 1024;
const PACKED_BYTES: usize = 1024 * 1024;
const PACKED_KEY: usize = 256;

enum SampleKey {
    Packed(usize, std::ops::Range<u16>),
    Owned(Box<[u8]>),
}
impl SampleKey {
    fn bytes<'a>(&'a self, blocks: &'a [Vec<u8>]) -> &'a [u8] {
        match self {
            Self::Packed(i, r) => &blocks[*i][r.start as usize..r.end as usize],
            Self::Owned(key) => key,
        }
    }
}

struct Sample<T> {
    blocks: smallvec::SmallVec<[Vec<u8>; 1]>,
    rows: Vec<(SampleKey, T)>,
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
            blocks: smallvec::SmallVec::new(),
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
            // Wait for a real member and bound the hint from COUNT. Growing
            // one row at a time leaves large buffers in the allocator cache.
            if self.seen == 1 {
                self.rows.reserve_exact(self.limit.min(1024));
            }
            let field = if key.len() <= PACKED_KEY
                && key.len().saturating_mul(self.limit) <= PACKED_BYTES
            {
                if self
                    .blocks
                    .last()
                    .is_none_or(|b| b.len() + key.len() > BLOCK_BYTES)
                {
                    self.blocks.push(Vec::new());
                }
                let i = self.blocks.len() - 1;
                let block = &mut self.blocks[i];
                let start = block.len();
                block.extend_from_slice(key);
                SampleKey::Packed(i, start as u16..block.len() as u16)
            } else {
                SampleKey::Owned(key.into())
            };
            self.rows.push((field, value()));
        } else {
            let i = self.rng.next(self.seen);
            if i < self.limit {
                let slot = &mut self.rows[i];
                let bytes = match &mut slot.0 {
                    SampleKey::Packed(i, r) => {
                        &mut self.blocks[*i][r.start as usize..r.end as usize]
                    }
                    SampleKey::Owned(key) => key.as_mut(),
                };
                if bytes.len() == key.len() {
                    bytes.copy_from_slice(key);
                } else {
                    slot.0 = SampleKey::Owned(key.into());
                }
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
            item(
                out,
                self.rows.first().map(|row| row.0.bytes(&self.blocks)),
                ver,
            );
            return Ok(());
        }
        if self.requested != 0 && self.limit == 0 {
            return Err(invalid("ERR response exceeds configured limit"));
        }
        let replace = self.requested < 0;
        let len = self.rows.len();
        let mut known = self.seen;
        if !replace || len < self.seen {
            // Randomize the reservoir in place, without a second index array.
            for i in 1..len {
                self.rows.swap(i, self.rng.next(i + 1));
            }
            known = 0;
        }
        let count = if replace && len != 0 { self.limit } else { len };
        let rows = (0..count).map(|i| {
            // With replacement, every previously drawn member has probability
            // 1/seen. The remaining mass reveals the next uniformly unseen row.
            let index = if replace {
                let draw = self.rng.next(self.seen);
                if draw < known {
                    draw
                } else {
                    known += 1;
                    known - 1
                }
            } else {
                i
            };
            let (key, value) = &self.rows[index];
            (key.bytes(&self.blocks), value)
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
    let mut values = name == b"HSCAN";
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
    let stop = cursor.saturating_add(limit);
    let mut position = 0;
    let mut in_page = || {
        let i = position;
        position += 1;
        (cursor..stop).contains(&i)
    };
    let mut emit = |k: &[u8], v: &[u8], score: Option<f64>| {
        if pattern
            .as_ref()
            .is_some_and(|p| !super::scan::member_matches(p, k))
        {
            return Ok(());
        }
        bulk(&mut payload, Some(k));
        returned += 1;
        if let Some(score) = score {
            let text = nazo_state::native::format_float(score);
            bulk(&mut payload, Some(text.as_bytes()));
            returned += 1;
        } else if values {
            bulk(&mut payload, Some(v));
            returned += 1;
        }
        if payload.len() > resp::MAX_FRAME - 64 {
            return Err(invalid("ERR response exceeds configured limit"));
        }
        Ok(())
    };
    let more = if name == b"HSCAN" {
        db.visit_hgetall(
            a.at(1),
            #[inline(always)]
            |k, v| {
                if in_page() {
                    emit(k, v, None)?;
                }
                Ok(())
            },
        )? > stop
    } else if name == b"ZSCAN" {
        // The inclusive stop rank probes for another page. Release the
        // read guard before matching members or formatting scores.
        let page = db.zrange_withscores(
            a.at(1),
            i64::try_from(cursor).unwrap_or(i64::MAX),
            i64::try_from(stop).unwrap_or(i64::MAX),
        )?;
        let more = page.len() > limit;
        for (key, score) in page.into_iter().take(limit) {
            emit(&key, &[], Some(score))?;
        }
        more
    } else {
        // Sets have no rank seek. Keep only this page in one byte buffer.
        let mut page = Vec::new();
        let mut ends = Vec::new();
        let total = db.visit_smembers(a.at(1), |key| {
            if in_page() {
                page.extend_from_slice(key);
                ends.push(page.len());
            }
            Ok(())
        })?;
        let mut start = 0;
        for end in ends {
            emit(&page[start..end], &[], None)?;
            start = end;
        }
        total > stop
    };
    count(out, b'*', 2);
    let next = if more { stop } else { 0 };
    bulk(out, Some(next.to_string().as_bytes()));
    count(out, b'*', returned);
    out.extend_from_slice(&payload);
    Ok(true)
}
