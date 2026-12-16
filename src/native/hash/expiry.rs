use super::*;
use crate::native::{ESC, corrupt};

const EXPIRING: u8 = b'e';
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum HashExpireCondition {
    #[default]
    Always,
    Nx,
    Xx,
    Gt,
    Lt,
}
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum HashCondition {
    #[default]
    Always,
    NoneExist,
    AllExist,
}
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum HashDeadline {
    #[default]
    Keep,
    Persist,
    At(u64),
}
#[derive(Clone, Copy)]
pub(in crate::native) struct Field<'a> {
    pub value: &'a [u8],
    pub expires: u64,
}
impl Field<'_> {
    pub(in crate::native) fn expired(self, now: u64) -> bool {
        self.expires != 0 && self.expires < now
    }
}
pub(in crate::native) type Fields<'a> = BTreeMap<&'a [u8], Field<'a>>;

#[inline]
pub(in crate::native) fn timed(value: Option<&[u8]>) -> bool {
    matches!(value, Some([ESC, b'e' | b'E', ..]))
}
fn deadline(bytes: &[u8]) -> io::Result<u64> {
    Ok(u64::from_le_bytes(bytes.try_into().map_err(|_| corrupt())?))
}
pub(super) fn find<'a>(
    value: Option<&'a [u8]>,
    name: &[u8],
    now: u64,
) -> io::Result<Option<Field<'a>>> {
    Ok(find_raw(value, name)?.filter(|field| !field.expired(now)))
}
pub(in crate::native) fn find_raw<'a>(
    value: Option<&'a [u8]>,
    name: &[u8],
) -> io::Result<Option<Field<'a>>> {
    if !timed(value) {
        return Ok(Ordered::open(value, HASH)?
            .find::<2>(name)?
            .map(|[_, value]| Field { value, expires: 0 }));
    }
    Ordered::find_indexed::<3>(value, EXPIRING, name)?
        .map(|[_, value, expiry]| {
            let expires = deadline(expiry)?;
            Ok(Field { value, expires })
        })
        .transpose()
}
pub(in crate::native) fn fields(value: Option<&[u8]>) -> io::Result<Fields<'_>> {
    let timed = timed(value);
    let mut raw = Ordered::open(value, if timed { EXPIRING } else { HASH })?.pack;
    let mut fields = BTreeMap::new();
    for _ in 0..raw.count {
        let key = raw.one()?;
        let value = ordered::hash_value(&mut raw, !timed)?;
        let expires = if timed { deadline(raw.one()?)? } else { 0 };
        fields.insert(key, Field { value, expires });
    }
    raw.done()?;
    Ok(fields)
}
pub(in crate::native) fn write_fields(fields: Fields<'_>) -> io::Result<Change<Vec<u8>>> {
    if fields.is_empty() {
        return Ok(Change::Delete);
    }
    if fields.values().all(|f| f.expires == 0) {
        return ordered::write(
            HASH,
            fields.len(),
            fields.into_iter().map(|(k, f)| [k, f.value]),
        );
    }
    let bytes = fields
        .iter()
        .map(|(k, f)| k.len() + f.value.len() + 20)
        .sum();
    let mut writer = ordered::Writer::new(EXPIRING, fields.len(), bytes)?;
    for (key, field) in fields {
        writer.push([key, field.value, &field.expires.to_le_bytes()])?;
    }
    Ok(writer.finish())
}
/// Encode a complete hash with absolute field deadlines. The source order is
/// independent of the native index order, and duplicate fields are rejected.
pub fn encode_hash_expirations<'a>(
    entries: impl IntoIterator<Item = (&'a [u8], &'a [u8], Option<u64>)>,
) -> io::Result<Change<Vec<u8>>> {
    let mut fields = Fields::new();
    for (name, value, expires) in entries {
        let expires = expires.unwrap_or(0);
        if expires > (1 << 48) - 1 {
            return Err(invalid("ERR invalid hash field expiration"));
        }
        if fields.insert(name, Field { value, expires }).is_some() {
            return Err(invalid("ERR duplicate hash field"));
        }
    }
    write_fields(fields)
}

pub(super) fn visit(
    value: Option<&[u8]>,
    now: u64,
    mut emit: impl FnMut(&[u8], &[u8]) -> io::Result<()>,
) -> io::Result<usize> {
    let mut raw = Ordered::open(value, EXPIRING)?.pack;
    let mut count = 0;
    for _ in 0..raw.count {
        let key = raw.one()?;
        let value = raw.one()?;
        let expires = deadline(raw.one()?)?;
        if expires == 0 || expires >= now {
            emit(key, value)?;
            count += 1;
        }
    }
    raw.done()?;
    Ok(count)
}
/// Whether a physical value still has any live hash fields. Other value types
/// pass through without decoding or allocation.
pub fn hash_value_alive(value: &[u8], now: u64) -> io::Result<bool> {
    if !timed(Some(value)) {
        return Ok(true);
    }
    let mut raw = Ordered::open(Some(value), EXPIRING)?.pack;
    for _ in 0..raw.count {
        raw.one()?;
        raw.one()?;
        let expires = deadline(raw.one()?)?;
        if expires == 0 || expires >= now {
            return Ok(true);
        }
    }
    raw.done()?;
    Ok(false)
}
/// Earliest future field deadline for time-dependent index observations.
pub fn hash_field_deadline(value: &[u8], now: u64) -> io::Result<Option<u64>> {
    if !timed(Some(value)) {
        return Ok(None);
    }
    let mut raw = Ordered::open(Some(value), EXPIRING)?.pack;
    let mut earliest = None;
    for _ in 0..raw.count {
        raw.one()?;
        raw.one()?;
        let expires = deadline(raw.one()?)?;
        if expires != 0 && expires >= now {
            earliest = Some(earliest.map_or(expires, |old: u64| old.min(expires)));
        }
    }
    raw.done()?;
    Ok(earliest)
}

/// Earliest stored field deadline, including fields awaiting active expiration.
pub fn hash_next_expiration(value: &[u8]) -> io::Result<Option<u64>> {
    hash_field_deadline(value, 0)
}

/// Remove due hash fields for an active expiration cycle. The caller retains
/// the key deadline when applying a replacement under the original write guard.
pub fn expire_hash_fields(value: &[u8], now: u64) -> io::Result<Change<Vec<u8>>> {
    if hash_next_expiration(value)?.is_none_or(|at| at >= now) {
        return Ok(Change::Keep);
    }
    let mut fields = fields(Some(value))?;
    fields.retain(|_, field| !field.expired(now));
    write_fields(fields)
}

impl<B: NativeBackend> Native<B> {
    /// Run a bounded active-expiration cycle for the backend's native values.
    /// Reads and writes retain their command-specific passive expiration rules.
    pub fn sweep_expired_fields(&self, budget: usize) -> io::Result<usize> {
        self.0.native_sweep_subexpiry(budget)
    }
    pub(super) fn edit_hash<R>(
        &self,
        key: &[u8],
        intent: super::super::WriteIntent<'_>,
        edit: impl FnOnce(Option<&[u8]>) -> io::Result<(Change<Vec<u8>>, R, bool)>,
    ) -> io::Result<R> {
        self.0
            .native_indexed_update(key, intent, |entry| match edit(entry.map(|e| e.value)) {
                Ok((mut change, result, recreated)) => {
                    if !recreated && let Change::Put { expires_at, .. } = &mut change {
                        *expires_at = entry.and_then(|e| e.expires_at);
                    }
                    (change, Ok(result))
                }
                Err(error) => (Change::Keep, Err(error)),
            })?
    }

    pub(super) fn hread_reclaim<R>(
        &self,
        key: &[u8],
        names: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        let now = self.0.native_time_millis();
        if !self.0.native_lazy_expiry_enabled() {
            return self.0.native_read(key, |raw| {
                let values = names
                    .iter()
                    .map(|name| find(raw, name, now).map(|field| field.map(|f| f.value)))
                    .collect::<io::Result<smallvec::SmallVec<[_; 8]>>>()?;
                Ok(read(&values))
            })?;
        }
        self.edit_with_intent(key, super::super::WriteIntent::HashFields(names), |raw| {
            let mut fields = fields(raw)?;
            let mut changed = false;
            for &name in names {
                if fields.get(name).is_some_and(|field| field.expired(now)) {
                    fields.remove(name);
                    changed = true;
                }
            }
            let values: smallvec::SmallVec<[_; 8]> = names
                .iter()
                .map(|name| fields.get(name).map(|field| field.value))
                .collect();
            let result = read(&values);
            let change = if changed {
                write_fields(fields)?
            } else {
                Change::Keep
            };
            Ok((change, result))
        })
    }

    /// Active expiration and HRANDFIELD remove all due fields atomically.
    pub fn hpurge_expired(&self, key: &[u8]) -> io::Result<()> {
        if !self.0.native_lazy_expiry_enabled() {
            return Ok(());
        }
        let now = self.0.native_time_millis();
        let due = self.0.native_read(key, |raw| {
            raw.map(hash_next_expiration)
                .transpose()
                .map(|at| at.flatten().is_some_and(|at| at < now))
        })??;
        if due {
            self.edit(key, |raw| {
                Ok((
                    raw.map(|value| expire_hash_fields(value, now))
                        .transpose()?
                        .unwrap_or(Change::Keep),
                    (),
                ))
            })?;
        }
        Ok(())
    }

    pub fn hfield_expire(
        &self,
        key: &[u8],
        names: &[&[u8]],
        expires: Option<u64>,
        condition: HashExpireCondition,
    ) -> io::Result<Vec<i64>> {
        let now = if self.0.native_lazy_expiry_enabled() {
            self.0.native_time_millis()
        } else {
            0
        };
        self.edit_with_intent(key, super::super::WriteIntent::HashFields(names), |raw| {
            let mut fields = fields(raw)?;
            let mut changed = false;
            let mut results = Vec::with_capacity(names.len());
            for &name in names {
                let Some(field) = fields.get_mut(name) else {
                    results.push(-2);
                    continue;
                };
                let code = if let Some(expires) = expires {
                    let allow = crate::native::field_expiry::condition_allows(
                        field.expires,
                        expires,
                        condition,
                    );
                    if !allow {
                        0
                    } else if expires <= now {
                        fields.remove(name);
                        changed = true;
                        2
                    } else {
                        field.expires = expires;
                        changed = true;
                        1
                    }
                } else if field.expired(now) {
                    -2
                } else if field.expires == 0 {
                    -1
                } else {
                    field.expires = 0;
                    changed = true;
                    1
                };
                results.push(code);
            }
            Ok((
                if changed {
                    write_fields(fields)?
                } else {
                    Change::Keep
                },
                results,
            ))
        })
    }
    pub fn hfield_ttls(
        &self,
        key: &[u8],
        names: &[&[u8]],
        absolute: bool,
        seconds: bool,
    ) -> io::Result<Vec<i64>> {
        let now = self.0.native_time_millis();
        self.0.native_read(key, |raw| {
            names
                .iter()
                .map(|name| {
                    Ok(match find(raw, name, now)? {
                        None => -2,
                        Some(f) if f.expires == 0 => -1,
                        Some(f) => {
                            let time = if absolute { f.expires } else { f.expires - now };
                            if seconds {
                                time.div_ceil(1000) as i64
                            } else {
                                time as i64
                            }
                        }
                    })
                })
                .collect()
        })?
    }
    pub fn hget_edit(
        &self,
        key: &[u8],
        names: &[&[u8]],
        expiry: HashDeadline,
        remove: bool,
    ) -> io::Result<Vec<Option<Vec<u8>>>> {
        let now = if self.0.native_lazy_expiry_enabled() {
            self.0.native_time_millis()
        } else {
            0
        };
        self.edit_with_intent(key, super::super::WriteIntent::HashFields(names), |raw| {
            let mut fields = fields(raw)?;
            let mut changed = false;
            let values = names
                .iter()
                .map(|&name| {
                    if fields.get(name).is_some_and(|field| field.expired(now)) {
                        fields.remove(name);
                        changed = true;
                        return None;
                    }
                    let field = fields.get_mut(name)?;
                    let value = field.value.to_vec();
                    match expiry {
                        HashDeadline::Keep => (),
                        HashDeadline::Persist => {
                            changed |= field.expires != 0;
                            field.expires = 0;
                        }
                        HashDeadline::At(at) => {
                            changed = true;
                            field.expires = at;
                        }
                    }
                    if remove || matches!(expiry, HashDeadline::At(at) if at <= now) {
                        fields.remove(name);
                        changed = true;
                    }
                    Some(value)
                })
                .collect();
            Ok((
                if changed {
                    write_fields(fields)?
                } else {
                    Change::Keep
                },
                values,
            ))
        })
    }
    pub fn hset_ex(
        &self,
        key: &[u8],
        pairs: &[(&[u8], &[u8])],
        condition: HashCondition,
        expiry: HashDeadline,
    ) -> io::Result<bool> {
        let now = if self.0.native_lazy_expiry_enabled() {
            self.0.native_time_millis()
        } else {
            0
        };
        self.edit_with_intent(key, super::super::WriteIntent::HashPairs(pairs), |raw| {
            let mut fields = fields(raw)?;
            let mut changed = false;
            if condition != HashCondition::Always {
                for &(key, _) in pairs {
                    if fields.get(key).is_some_and(|field| field.expired(now)) {
                        fields.remove(key);
                        changed = true;
                    }
                    let exists = fields.contains_key(key);
                    if exists != (condition == HashCondition::AllExist) {
                        return Ok((
                            if changed {
                                write_fields(fields)?
                            } else {
                                Change::Keep
                            },
                            false,
                        ));
                    }
                }
            }
            for &(key, value) in pairs {
                let expires = match expiry {
                    HashDeadline::Keep => fields.get(key).map_or(0, |f| f.expires),
                    HashDeadline::Persist => 0,
                    HashDeadline::At(at) => at,
                };
                if matches!(expiry, HashDeadline::At(at) if at <= now) {
                    fields.remove(key);
                } else {
                    fields.insert(key, Field { value, expires });
                }
            }
            Ok((write_fields(fields)?, true))
        })
    }
}

/// Visit live fields, borrowing field names and values from either hash encoding.
pub fn visit_hash_fields(
    value: &[u8],
    now: u64,
    mut emit: impl FnMut(&[u8], &[u8], Option<u64>) -> io::Result<()>,
) -> io::Result<usize> {
    let timed = timed(Some(value));
    let mut raw = Ordered::open(Some(value), if timed { EXPIRING } else { HASH })?.pack;
    let mut count = 0;
    for _ in 0..raw.count {
        let key = raw.one()?;
        let value = ordered::hash_value(&mut raw, !timed)?;
        let expires = if timed { deadline(raw.one()?)? } else { 0 };
        if expires == 0 || expires >= now {
            emit(key, value, (expires != 0).then_some(expires))?;
            count += 1;
        }
    }
    raw.done()?;
    Ok(count)
}
