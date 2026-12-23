use super::{
    BTreeMap, Change, FieldEdits, FieldState, HASH, HashSource, Native, NativeBackend, Ordered,
    invalid, io, ordered,
};
use crate::native::WriteIntent;
use crate::native::{ESC, ordered::deadline};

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
pub(crate) struct Field<'a> {
    pub value: &'a [u8],
    pub expires: u64,
}
impl Field<'_> {
    pub(in crate::native) fn expired(self, now: u64) -> bool {
        self.expires != 0 && self.expires < now
    }
}
pub(crate) type Fields<'a> = BTreeMap<&'a [u8], Field<'a>>;

#[inline]
pub(in crate::native) fn timed(value: Option<&[u8]>) -> bool {
    matches!(value, Some([ESC, b'e' | b'E', ..]))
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
pub(crate) fn fields(value: Option<&[u8]>) -> io::Result<Fields<'_>> {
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
pub(crate) fn write_fields(fields: Fields<'_>) -> io::Result<Change<Vec<u8>>> {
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

    // Run the same conditional and duplicate-name semantics on either a
    // borrowed projection or the compact map. Only requested fields can change.
    fn edit_selected<R>(
        &self,
        key: &[u8],
        intent: WriteIntent<'_>,
        run: impl for<'a> FnOnce(&mut Fields<'a>, WriteIntent<'a>) -> io::Result<(bool, R)>,
    ) -> io::Result<R> {
        let mut run = Some(run);
        if let Some(r) = self.resident_edit(key, |h| {
            let names: std::collections::BTreeSet<_> = match intent {
                WriteIntent::HashPairs(pairs) => pairs.iter().map(|p| p.0).collect(),
                WriteIntent::HashFields(names) => names.iter().copied().collect(),
                _ => unreachable!(),
            };
            let mut map = Fields::new();
            for &k in &names {
                if let Some((value, expires)) = h.field(k) {
                    map.insert(k, Field { value, expires });
                }
            }
            let (changed, result) = run.take().unwrap()(&mut map, intent)?;
            let mut edits = FieldEdits::new();
            if changed {
                for k in names {
                    let state = match (map.get(k), h.field(k)) {
                        (None, None) => continue,
                        (None, Some(_)) => FieldState::Absent,
                        (Some(f), Some((v, _))) if f.value == v => {
                            FieldState::Expiration(f.expires)
                        }
                        (Some(f), _) => FieldState::Value(f.value.to_vec(), f.expires),
                    };
                    edits.push((k.to_vec(), state));
                }
            }
            Ok((edits, result))
        }) {
            return r;
        }
        self.edit_with_intent(key, intent, |raw| {
            let mut map = fields(raw)?;
            let (changed, result) = run.unwrap()(&mut map, intent)?;
            Ok((
                if changed {
                    write_fields(map)?
                } else {
                    Change::Keep
                },
                result,
            ))
        })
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
        self.edit_selected(key, WriteIntent::HashFields(names), |fields, _| {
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
            Ok((changed, result))
        })
    }

    /// Active expiration and HRANDFIELD remove all due fields atomically.
    pub fn hpurge_expired(&self, key: &[u8]) -> io::Result<()> {
        if !self.0.native_lazy_expiry_enabled() {
            return Ok(());
        }
        let now = self.0.native_time_millis();
        if let Some(r) = self.resident_edit(key, |h| {
            let mut ops = FieldEdits::new();
            h.due(now, &mut |k| ops.push((k.to_vec(), FieldState::Absent)));
            Ok((ops, ()))
        }) {
            return r;
        }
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
        let decide = |old: u64| {
            if let Some(at) = expires {
                if !crate::native::field_expiry::condition_allows(old, at, condition) {
                    0
                } else if at <= now {
                    2
                } else {
                    1
                }
            } else if old == 0 {
                -1
            } else if old < now {
                -2
            } else {
                1
            }
        };
        let intent = WriteIntent::HashFields(names);
        let new_at = expires.unwrap_or(0);
        let apply = |fields: &mut Fields<'_>, _: WriteIntent<'_>| {
            let mut changed = false;
            let mut results = Vec::with_capacity(names.len());
            for &name in names {
                let Some(field) = fields.get_mut(name) else {
                    results.push(-2);
                    continue;
                };
                let code = decide(field.expires);
                if code == 2 {
                    fields.remove(name);
                } else if code == 1 {
                    field.expires = new_at;
                }
                changed |= code > 0;
                results.push(code);
            }
            Ok((changed, results))
        };
        // A single new_at change needs neither a working map nor a second
        // lookup. Repeated names in a multi-field request see prior edits.
        if let &[name] = names {
            if let Some(result) = self.resident_edit(key, |h| {
                let code = h.field(name).map_or(-2, |(_, old)| decide(old));
                let mut edits = FieldEdits::new();
                if code > 0 {
                    let state = if code == 2 {
                        FieldState::Absent
                    } else {
                        FieldState::Expiration(new_at)
                    };
                    edits.push((name.to_vec(), state));
                }
                Ok((edits, vec![code]))
            }) {
                return result;
            }
            self.edit_bytes(key, intent, |raw| {
                // Timed packed hashes already reserve a u64 per field. A
                // renewal changes neither offsets nor the ordered directory.
                // A removal or persist may change the representation.
                if let Some(value) = raw
                    && timed(raw)
                    && new_at > now
                {
                    let Some([_, _, stamp]) = Ordered::find_indexed::<3>(raw, EXPIRING, name)?
                    else {
                        return Ok((Change::Keep.into(), vec![-2]));
                    };
                    let code = decide(deadline(stamp)?);
                    if code != 1 {
                        return Ok((Change::Keep.into(), vec![code]));
                    }
                    let offset = stamp.as_ptr().addr() - value.as_ptr().addr();
                    let patch =
                        crate::BytePatch::single(value.len(), offset, &new_at.to_le_bytes())?;
                    return Ok((crate::ByteEdit::Patch(patch), vec![code]));
                }
                let mut map = fields(raw)?;
                let (changed, result) = apply(&mut map, intent)?;
                let change = if changed {
                    write_fields(map)?
                } else {
                    Change::Keep
                };
                Ok((change.into(), result))
            })
        } else {
            self.edit_selected(key, intent, apply)
        }
    }
    pub fn hfield_ttls(
        &self,
        key: &[u8],
        names: &[&[u8]],
        absolute: bool,
        seconds: bool,
    ) -> io::Result<Vec<i64>> {
        let now = self.0.native_time_millis();
        let ttl = |at: Option<u64>| match at {
            None => -2,
            Some(0) => -1,
            Some(t) if t < now => -2,
            Some(t) => {
                let t = if absolute { t } else { t - now };
                if seconds {
                    t.div_ceil(1000) as i64
                } else {
                    t as i64
                }
            }
        };
        self.0.native_hash_read(key, |source| {
            let raw = match source {
                Some(HashSource::Resident(h)) => {
                    return Ok(names.iter().map(|k| ttl(h.field(k).map(|p| p.1))).collect());
                }
                Some(HashSource::Bytes(v)) => Some(v),
                None => None,
            };
            names
                .iter()
                .map(|k| Ok(ttl(find_raw(raw, k)?.map(|f| f.expires))))
                .collect()
        })
    }
    pub fn hget_edit(
        &self,
        key: &[u8],
        names: &[&[u8]],
        expiry: HashDeadline,
        remove: bool,
    ) -> io::Result<Vec<Option<Vec<u8>>>> {
        self.hget_edit_projected(key, names, expiry, remove, |values| {
            Ok(values
                .iter()
                .map(|value| value.map(<[u8]>::to_vec))
                .collect())
        })
    }

    /// Project the selected field values while they are borrowed, before
    /// publishing any of the requested edits. Projection failure publishes
    /// none of this command's changes.
    pub fn hget_edit_projected<R>(
        &self,
        key: &[u8],
        names: &[&[u8]],
        expiry: HashDeadline,
        remove: bool,
        project: impl FnOnce(&[Option<&[u8]>]) -> io::Result<R>,
    ) -> io::Result<R> {
        let now = if self.0.native_lazy_expiry_enabled() {
            self.0.native_time_millis()
        } else {
            0
        };
        self.edit_selected(key, WriteIntent::HashFields(names), |fields, _| {
            let mut changed = false;
            let values: smallvec::SmallVec<[_; 8]> = names
                .iter()
                .map(|&name| {
                    if fields.get(name).is_some_and(|field| field.expired(now)) {
                        fields.remove(name);
                        changed = true;
                        return None;
                    }
                    let field = fields.get_mut(name)?;
                    let value = field.value;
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
            Ok((changed, project(&values)?))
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
        self.edit_selected(key, WriteIntent::HashPairs(pairs), |fields, intent| {
            let WriteIntent::HashPairs(pairs) = intent else {
                unreachable!()
            };
            let mut changed = false;
            if condition != HashCondition::Always {
                for &(key, _) in pairs {
                    if fields.get(key).is_some_and(|field| field.expired(now)) {
                        fields.remove(key);
                        changed = true;
                    }
                    let exists = fields.contains_key(key);
                    if exists != (condition == HashCondition::AllExist) {
                        return Ok((changed, false));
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
            Ok((true, true))
        })
    }
}

/// Visit live fields, borrowing field names and values from either hash encoding.
pub fn visit_hash_fields<'a>(
    value: &'a [u8],
    now: u64,
    mut emit: impl FnMut(&'a [u8], &'a [u8], Option<u64>) -> io::Result<()>,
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
