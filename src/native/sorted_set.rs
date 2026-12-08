use super::{
    Change, Native, NativeBackend, corrupt, invalid,
    packed::{Pack, append, header, range, take_array, write_header},
};
use std::{collections::BTreeMap, io};
const ZSET: u8 = b'z';
fn next<'a>(data: &mut Pack<'a>) -> io::Result<(&'a [u8], f64)> {
    let score = f64::from_le_bytes(take_array(&mut data.data)?);
    if score.is_nan() {
        return Err(corrupt());
    }
    Ok((data.one()?, score))
}
fn by_member<'a>(mut data: Pack<'a>) -> io::Result<BTreeMap<&'a [u8], f64>> {
    let mut entries = BTreeMap::new();
    for _ in 0..data.count {
        let (member, score) = next(&mut data)?;
        entries.insert(member, score);
    }
    data.done()?;
    Ok(entries)
}
fn write(entries: BTreeMap<&[u8], f64>) -> io::Result<Change<Vec<u8>>> {
    if entries.is_empty() {
        return Ok(Change::Delete);
    }
    let mut sorted: Vec<_> = entries.into_iter().collect();
    // Members start in byte order. All scores are non-NaN, -0 normalized to +0.
    sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut out = header(ZSET, sorted.len())?;
    for (member, score) in sorted {
        out.extend(score.to_le_bytes());
        append(&mut out, member)?;
    }
    Ok(Change::set(out))
}

fn edit_one(
    mut pack: Pack<'_>,
    member: &[u8],
    score: Option<f64>,
) -> io::Result<(Change<Vec<u8>>, usize)> {
    let body = pack.data;
    let mut old = None;
    let mut insertion = None;
    for _ in 0..pack.count {
        let start = body.len() - pack.data.len();
        let (name, previous_score) = next(&mut pack)?;
        if name == member {
            if old.is_some() {
                return Err(corrupt());
            }
            old = Some((start, body.len() - pack.data.len(), previous_score));
        }
        if insertion.is_none()
            && score.is_some_and(|s| s.total_cmp(&previous_score).then(member.cmp(name)).is_lt())
        {
            insertion = Some(start);
        }
    }
    pack.done()?;
    if old.map(|(_, _, s)| s) == score {
        return Ok((Change::Keep, 0));
    }

    let added = usize::from(old.is_none());
    let removed = usize::from(score.is_none());
    let count = (pack.count - removed)
        .checked_add(added)
        .ok_or_else(corrupt)?;
    if count == 0 {
        return Ok((Change::Delete, removed));
    }

    let insertion = insertion.unwrap_or(body.len());
    let (start, end) = old.map_or((insertion, insertion), |(start, end, _)| (start, end));
    let extra = score.map_or(0, |_| 12 + member.len());
    let mut out = Vec::with_capacity(6 + body.len() - (end - start) + extra);
    write_header(&mut out, ZSET, count)?;
    // Copy the unmodified runs around the removed and inserted positions.
    out.extend_from_slice(&body[..start.min(insertion)]);
    if insertion >= end {
        out.extend_from_slice(&body[end..insertion]);
    }
    if let Some(score) = score {
        out.extend(score.to_le_bytes());
        append(&mut out, member)?;
    }
    if insertion < start {
        out.extend_from_slice(&body[insertion..start]);
    }
    out.extend_from_slice(&body[end.max(insertion)..]);
    Ok((Change::set(out), added + removed))
}

impl<B: NativeBackend> Native<B> {
    /// redis-rs member/score argument order.
    pub fn zadd(&self, key: &[u8], member: &[u8], score: f64) -> io::Result<usize> {
        self.zadd_multiple(key, &[(score, member)])
    }
    pub fn zadd_multiple(&self, key: &[u8], members: &[(f64, &[u8])]) -> io::Result<usize> {
        if members.is_empty() {
            return Err(invalid("ZADD requires at least one member and score"));
        }
        if members.iter().any(|m| m.0.is_nan()) {
            return Err(invalid("ERR value is not a valid float"));
        }
        self.edit(key, |v| {
            let pack = Pack::open(v, ZSET)?;
            if let [(score, member)] = members {
                let score = if *score == 0. { 0. } else { *score };
                return edit_one(pack, member, Some(score));
            }
            let mut all = by_member(pack)?;
            let before = all.len();
            let mut changed = false;
            for &(score, member) in members {
                let canonical = if score == 0. { 0. } else { score };
                changed |= all.insert(member, canonical) != Some(canonical);
            }
            let added = all.len() - before;
            Ok((if changed { write(all)? } else { Change::Keep }, added))
        })
    }
    pub fn zrem(&self, key: &[u8], members: &[&[u8]]) -> io::Result<usize> {
        if members.is_empty() {
            return Err(invalid("ZREM requires at least one member"));
        }
        self.edit(key, |v| {
            let pack = Pack::open(v, ZSET)?;
            if let [member] = members {
                return edit_one(pack, member, None);
            }
            let mut all = by_member(pack)?;
            let n = members.iter().filter(|&&m| all.remove(m).is_some()).count();
            Ok((if n == 0 { Change::Keep } else { write(all)? }, n))
        })
    }
    pub fn zcard(&self, key: &[u8]) -> io::Result<usize> {
        self.0
            .native_read(key, |v| Ok(Pack::open(v, ZSET)?.count))?
    }
    pub fn zscore(&self, key: &[u8], member: &[u8]) -> io::Result<Option<f64>> {
        self.0.native_read(key, |v| {
            let mut data = Pack::open(v, ZSET)?;
            for _ in 0..data.count {
                let (name, score) = next(&mut data)?;
                if name == member {
                    return Ok(Some(score));
                }
            }
            Ok(None)
        })?
    }
    pub fn visit_zrange(
        &self,
        key: &[u8],
        start: i64,
        stop: i64,
        mut visit: impl FnMut(&[u8], f64) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.0.native_read(key, |v| {
            let mut data = Pack::open(v, ZSET)?;
            let bounds = range(data.count, start, stop);
            if !bounds.is_empty() {
                for i in 0..bounds.end {
                    let (member, score) = next(&mut data)?;
                    if i >= bounds.start {
                        visit(member, score)?;
                    }
                }
            }
            Ok(bounds.len())
        })?
    }
    pub fn zrange_withscores(
        &self,
        key: &[u8],
        start: i64,
        stop: i64,
    ) -> io::Result<Vec<(Vec<u8>, f64)>> {
        let mut entries = Vec::new();
        self.visit_zrange(key, start, stop, |m, s| {
            entries.push((m.to_vec(), s));
            Ok(())
        })?;
        Ok(entries)
    }
    pub fn zrange(&self, key: &[u8], start: i64, stop: i64) -> io::Result<Vec<Vec<u8>>> {
        let mut members = Vec::new();
        self.visit_zrange(key, start, stop, |m, _| {
            members.push(m.to_vec());
            Ok(())
        })?;
        Ok(members)
    }
}
