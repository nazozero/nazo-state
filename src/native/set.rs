use super::{
    Change, Native, NativeBackend, invalid,
    ordered::{self, Ordered},
    packed::Pack,
};
use std::{collections::BTreeSet, io};
pub(super) mod expiry;
#[cfg(test)]
mod tests;
const SET: u8 = b's';
impl<B: NativeBackend> Native<B> {
    pub fn sadd(&self, key: &[u8], members: &[&[u8]]) -> io::Result<usize> {
        self.change_set(key, members, true)
    }
    pub fn srem(&self, key: &[u8], members: &[&[u8]]) -> io::Result<usize> {
        self.change_set(key, members, false)
    }
    fn change_set(&self, key: &[u8], members: &[&[u8]], add: bool) -> io::Result<usize> {
        if members.is_empty() {
            return Err(invalid("set operation requires at least one member"));
        }
        self.edit_set(key, |v| {
            if expiry::timed(v) {
                let now = if self.0.native_lazy_expiry_enabled() {
                    self.0.native_time_millis()
                } else {
                    0
                };
                return expiry::change(v, members, add, now);
            }
            let old = Ordered::open(v, SET)?;
            if let [member] = members {
                return old
                    .edit_one(SET, member, add.then_some([*member]))
                    .map(|(change, result)| (change, result, false));
            }
            let mut data = old.pack;
            let mut all = BTreeSet::new();
            for _ in 0..data.count {
                all.insert(data.one()?);
            }
            data.done()?;
            let before = all.len();
            for &member in members {
                if add {
                    all.insert(member);
                } else {
                    all.remove(member);
                }
            }
            let changed = before.abs_diff(all.len());
            if changed == 0 {
                return Ok((Change::Keep, 0, false));
            }
            Ok((
                ordered::write(SET, all.len(), all.into_iter().map(|member| [member]))?,
                changed,
                false,
            ))
        })
    }
    pub fn scard(&self, key: &[u8]) -> io::Result<usize> {
        self.0.native_read(key, |v| {
            Ok(Ordered::open(v, if expiry::timed(v) { b'u' } else { SET })?
                .pack
                .count)
        })?
    }
    pub fn sismember(&self, key: &[u8], member: &[u8]) -> io::Result<bool> {
        let found = self.0.native_read(key, |v| -> io::Result<Option<bool>> {
            if expiry::timed(v) {
                return Ok(match expiry::find(v, member)? {
                    Some(at) if at != 0 && at < self.0.native_time_millis() => None,
                    value => Some(value.is_some()),
                });
            }
            if Ordered::is_indexed(v, SET) {
                return Ok(Some(Ordered::find_indexed::<1>(v, SET, member)?.is_some()));
            }
            let mut data = Pack::open(v, SET)?;
            for _ in 0..data.count {
                let element = data.one()?;
                if element >= member {
                    return Ok(Some(element == member));
                }
            }
            Ok(Some(false))
        })??;
        match found {
            Some(found) => Ok(found),
            None => self.smember_reclaim(key, &[member]).map(|values| values[0]),
        }
    }
    pub fn visit_smembers(
        &self,
        key: &[u8],
        mut visit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.0.native_read(key, |v| {
            if expiry::timed(v) {
                return expiry::visit_set_members(v, self.0.native_time_millis(), |member, _| {
                    visit(member)
                });
            }
            let mut data = Ordered::open(v, SET)?.pack;
            for _ in 0..data.count {
                visit(data.one()?)?;
            }
            data.done()?;
            Ok(data.count)
        })?
    }
    pub fn smembers(&self, key: &[u8]) -> io::Result<Vec<Vec<u8>>> {
        let mut members = Vec::new();
        self.visit_smembers(key, |member| {
            members.push(member.to_vec());
            Ok(())
        })?;
        Ok(members)
    }
}

/// Decode a set into borrowed members for a consistent multi-key command.
pub fn set_members(value: Option<&[u8]>) -> io::Result<BTreeSet<&[u8]>> {
    if expiry::timed(value) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        return expiry::set_members_at(value, now);
    }
    let mut data = Ordered::open(value, SET)?.pack;
    let mut members = BTreeSet::new();
    for _ in 0..data.count {
        members.insert(data.one()?);
    }
    data.done()?;
    Ok(members)
}

/// Encode a destination set after an atomic set operation.
pub fn encode_set(members: &BTreeSet<&[u8]>) -> io::Result<Change<Vec<u8>>> {
    ordered::write(SET, members.len(), members.iter().map(|&v| [v]))
}

impl<B: NativeBackend> Native<B> {
    pub fn smismember(&self, key: &[u8], members: &[&[u8]]) -> io::Result<Vec<bool>> {
        let result = self
            .0
            .native_read(key, |raw| -> io::Result<Option<Vec<bool>>> {
                if expiry::timed(raw) {
                    let now = self.0.native_time_millis();
                    let mut found = Vec::with_capacity(members.len());
                    for member in members {
                        match expiry::find(raw, member)? {
                            Some(at) if at != 0 && at < now => return Ok(None),
                            at => found.push(at.is_some()),
                        }
                    }
                    return Ok(Some(found));
                }
                let old = Ordered::open(raw, SET)?;
                members
                    .iter()
                    .map(|member| old.find::<1>(member).map(|v| v.is_some()))
                    .collect::<io::Result<Vec<_>>>()
                    .map(Some)
            })??;
        match result {
            Some(found) => Ok(found),
            None => self.smember_reclaim(key, members),
        }
    }

    pub fn spop_count(
        &self,
        key: &[u8],
        count: usize,
        mut random: impl FnMut(usize) -> usize,
    ) -> io::Result<Vec<Vec<u8>>> {
        self.edit(key, |raw| {
            if expiry::timed(raw) {
                let mut members = expiry::set_expirations(raw)?;
                if count == 0 {
                    return Ok((Change::Keep, Vec::new()));
                }
                let now = if self.0.native_lazy_expiry_enabled() {
                    self.0.native_time_millis()
                } else {
                    0
                };
                members.retain(|_, at| *at == 0 || *at >= now);
                let mut values: Vec<_> = members.keys().copied().collect();
                let count = count.min(values.len());
                for i in 0..count {
                    let next = i + random(values.len() - i);
                    values.swap(i, next);
                }
                let mut result = Vec::with_capacity(count);
                for &member in &values[..count] {
                    result.push(member.to_vec());
                    members.remove(member);
                }
                return Ok((expiry::encode_set_expirations(&members)?, result));
            }
            let members = set_members(raw)?;
            let mut values: Vec<_> = members.iter().copied().collect();
            let count = count.min(values.len());
            for i in 0..count {
                let next = i + random(values.len() - i);
                values.swap(i, next);
            }
            let chosen = &values[..count];
            let result = chosen.iter().map(|v| v.to_vec()).collect();
            let kept = values[count..].iter().copied().collect();
            Ok((
                if count == 0 {
                    Change::Keep
                } else {
                    encode_set(&kept)?
                },
                result,
            ))
        })
    }
}
