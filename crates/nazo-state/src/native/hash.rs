pub(crate) mod expiry;
mod import;
use super::{
    Change, Native, NativeBackend, field_expiry, invalid,
    ordered::{self, FieldWrite, Ordered},
    packed::Pack,
};
pub use import::HashFieldset;
use std::{collections::BTreeMap, io};

/// A borrowed view. Field data cannot escape the owning read guard.
#[doc(hidden)]
pub type HashVisitor<'a> = dyn FnMut(&[u8], &[u8], u64) -> io::Result<()> + 'a;
#[doc(hidden)]
pub enum HashSource<'a> {
    Bytes(&'a [u8]),
    Resident(&'a dyn HashView),
}
#[doc(hidden)]
pub trait HashView {
    fn directory(&self) -> Option<&crate::byte_memory::NativeHash> {
        None
    }
    fn field(&self, name: &[u8]) -> Option<(&[u8], u64)>;
    fn count(&self) -> usize;
    fn visit(&self, emit: &mut crate::native::hash::HashVisitor<'_>) -> io::Result<()>;
    fn due(&self, now: u64, emit: &mut dyn FnMut(&[u8])) -> Option<u64>;
}
#[doc(hidden)]
#[derive(Debug)]
pub enum FieldState {
    Absent,
    Value(Vec<u8>, u64),
    Expiration(u64),
}
#[doc(hidden)]
pub type FieldEdits = smallvec::SmallVec<[(Vec<u8>, FieldState); 1]>;
#[doc(hidden)]
pub type HashEdit<'a> =
    dyn FnMut(&dyn HashView, Option<crate::time::Instant>) -> io::Result<FieldEdits> + 'a;

/// Stored field count, including fields awaiting active expiration.
pub fn hash_len(raw: Option<&[u8]>) -> io::Result<usize> {
    Ok(
        Ordered::open(raw, if expiry::timed(raw) { b'e' } else { HASH })?
            .pack
            .count,
    )
}

impl<B: NativeBackend> Native<B> {
    fn resident_edit<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(&dyn HashView) -> io::Result<(FieldEdits, R)>,
    ) -> Option<io::Result<R>> {
        let mut result = None;
        let mut call = Some(f);
        let res = self.0.native_set_store()?.edit_hash(key, &mut |v, _| {
            let (ops, r) = call.take().unwrap()(v)?;
            result = Some(r);
            Ok(ops)
        })?;
        Some(res.map(|()| result.unwrap()))
    }
}
const HASH: u8 = b'h';
pub(crate) fn put_one<'v>(
    v: Option<&[u8]>,
    field: &[u8],
    value: &'v [u8],
) -> io::Result<(FieldWrite<'v>, usize)> {
    let old = Ordered::open(v, HASH)?;
    if let Some(raw) = v
        && let Some([_, prev]) = old.find::<2>(field)?
    {
        return Ok((old.replace_value(raw, prev, value)?, 0));
    }
    let (change, n) = old.edit_one(HASH, field, Some([field, value]))?;
    Ok((FieldWrite::Value(change), n))
}
fn all(data: Pack<'_>) -> io::Result<BTreeMap<&[u8], &[u8]>> {
    let mut items = data;
    let mut map = BTreeMap::new();
    for _ in 0..items.count {
        map.insert(items.one()?, ordered::hash_value(&mut items, true)?);
    }
    items.done()?;
    Ok(map)
}
fn write(map: BTreeMap<&[u8], &[u8]>) -> io::Result<Change<Vec<u8>>> {
    ordered::write(
        HASH,
        map.len(),
        map.into_iter().map(|(key, value)| [key, value]),
    )
}
impl<B: NativeBackend> Native<B> {
    pub fn hget(&self, key: &[u8], field: &[u8]) -> io::Result<Option<Vec<u8>>> {
        self.hread(key, field, |v| v.map(<[u8]>::to_vec))
    }
    pub fn hread<R>(
        &self,
        key: &[u8],
        field: &[u8],
        f: impl FnOnce(Option<&[u8]>) -> R,
    ) -> io::Result<R> {
        let mut read = Some(f);
        let result = self.0.native_hash_read(key, |source| {
            let v = match source {
                Some(HashSource::Resident(h)) => {
                    let field = h.field(field);
                    if field.is_some_and(|(_, at)| at != 0 && at < self.0.native_time_millis()) {
                        return Ok(None);
                    }
                    return Ok(Some(read.take().unwrap()(field.map(|f| f.0))));
                }
                Some(HashSource::Bytes(v)) => Some(v),
                None => None,
            };
            if expiry::timed(v) {
                let found = expiry::find_raw(v, field)?;
                if found.is_some_and(|field| field.expired(self.0.native_time_millis())) {
                    return Ok(None);
                }
                return Ok(Some(read.take().unwrap()(found.map(|f| f.value))));
            }
            if Ordered::is_indexed(v, HASH) {
                return Ok(Some(read.take().unwrap()(
                    Ordered::find_indexed::<2>(v, HASH, field)?.map(|[_, value]| value),
                )));
            }
            let mut data = Pack::open(v, HASH)?;
            for _ in 0..data.count {
                let name = data.one()?;
                let value = data.one()?;
                match name.cmp(field) {
                    std::cmp::Ordering::Less => continue,
                    std::cmp::Ordering::Equal => {
                        return Ok(Some(read.take().unwrap()(Some(value))));
                    }
                    std::cmp::Ordering::Greater => break,
                }
            }
            Ok(Some(read.take().unwrap()(None)))
        })?;
        match result {
            Some(value) => Ok(value),
            None => self.hread_reclaim(key, &[field], |fields| read.take().unwrap()(fields[0])),
        }
    }
    pub fn hexists(&self, key: &[u8], field: &[u8]) -> io::Result<bool> {
        self.hread(key, field, |v| v.is_some())
    }
    pub fn hset(&self, key: &[u8], field: &[u8], value: &[u8]) -> io::Result<usize> {
        self.hset_multiple(key, &[(field, value)])
    }
    pub fn hset_multiple(&self, key: &[u8], fields: &[(&[u8], &[u8])]) -> io::Result<usize> {
        if fields.is_empty() {
            return Err(invalid("HSET requires at least one field and value"));
        }
        if let [(field, value)] = fields
            && let Some(r) = self
                .0
                .native_set_store()
                .and_then(|s| s.put_hash_field(key, field, value))
        {
            return r;
        }
        if let Some(r) = self.resident_edit(key, |h| {
            let mut ops = FieldEdits::new();
            let mut added = 0;
            if let [(k, v)] = fields {
                added = usize::from(h.field(k).is_none());
                ops.push((k.to_vec(), FieldState::Value(v.to_vec(), 0)));
            } else {
                for (k, v) in fields.iter().copied().collect::<BTreeMap<_, _>>() {
                    added += usize::from(h.field(k).is_none());
                    ops.push((k.to_vec(), FieldState::Value(v.to_vec(), 0)));
                }
            }
            Ok((ops, added))
        }) {
            return r;
        }
        self.edit_bytes(key, super::WriteIntent::HashPairs(fields), |v| {
            if expiry::timed(v) {
                let mut map = expiry::fields(v)?;
                let before = map.len();
                for &(key, value) in fields {
                    map.insert(key, expiry::Field { value, expires: 0 });
                }
                let added = map.len() - before;
                return Ok((expiry::write_fields(map)?.into(), added));
            }
            if let [(field, value)] = fields {
                let (write, added) = put_one(v, field, value)?;
                return Ok((write.into_edit()?, added));
            }
            let old = Ordered::open(v, HASH)?;
            let mut map = all(old.pack)?;
            let before = map.len();
            for &(k, v) in fields {
                map.insert(k, v);
            }
            let added = map.len() - before;
            Ok((write(map)?.into(), added))
        })
    }
    pub fn hlen(&self, key: &[u8]) -> io::Result<usize> {
        self.0.native_hash_read(key, |source| match source {
            Some(HashSource::Resident(h)) => Ok(h.count()),
            Some(HashSource::Bytes(v)) => hash_len(Some(v)),
            None => Ok(0),
        })
    }
    pub fn hdel(&self, key: &[u8], fields: &[&[u8]]) -> io::Result<usize> {
        if fields.is_empty() {
            return Err(invalid("HDEL requires at least one field"));
        }
        if let Some(r) = self.resident_edit(key, |h| {
            let mut ops = FieldEdits::new();
            let mut seen = std::collections::BTreeSet::new();
            for &k in fields {
                if (fields.len() == 1 || seen.insert(k)) && h.field(k).is_some() {
                    ops.push((k.to_vec(), FieldState::Absent));
                }
            }
            let n = ops.len();
            Ok((ops, n))
        }) {
            return r;
        }
        self.edit_with_intent(key, super::WriteIntent::HashFields(fields), |v| {
            if expiry::timed(v) {
                let mut map = expiry::fields(v)?;
                let removed = fields
                    .iter()
                    .filter(|&&name| map.remove(name).is_some())
                    .count();
                return Ok((
                    if removed == 0 {
                        Change::Keep
                    } else {
                        expiry::write_fields(map)?
                    },
                    removed,
                ));
            }
            let old = Ordered::open(v, HASH)?;
            if let [field] = fields {
                return old.edit_one::<2>(HASH, field, None);
            }
            let mut map = all(old.pack)?;
            let n = fields.iter().filter(|&&f| map.remove(f).is_some()).count();
            Ok((if n == 0 { Change::Keep } else { write(map)? }, n))
        })
    }
    pub fn visit_hgetall(
        &self,
        key: &[u8],
        visit: impl FnMut(&[u8], &[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.visit_hash_page(key, 0..usize::MAX, visit)
    }

    /// Visit a half-open range of live fields in HGETALL order and return the
    /// total live count. A malformed packed tail can fail after earlier visits.
    pub fn visit_hash_page(
        &self,
        key: &[u8],
        page: std::ops::Range<usize>,
        mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.0.native_hash_read(key, |source| {
            if let Some(HashSource::Resident(h)) = &source
                && let Some(directory) = h.directory()
                && let Some(result) = directory.visit_plain(page.clone(), &mut visit)
            {
                return result;
            }
            // Overlays and timed fields need visible ranks. Packed values also
            // require validation through the end of the image.
            if page == (0..usize::MAX) {
                return self.visit_hash_source(source, visit);
            }
            let mut position = 0;
            self.visit_hash_source(source, |k, v| {
                if page.contains(&position) {
                    visit(k, v)?;
                }
                position += 1;
                Ok(())
            })
        })
    }

    fn visit_hash_source(
        &self,
        source: Option<HashSource<'_>>,
        mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        let v = match source {
            Some(HashSource::Resident(h)) => {
                let mut n = 0;
                let now = self.0.native_time_millis();
                h.visit(&mut |k, v, at| {
                    if !field_expiry::expired(at, now) {
                        visit(k, v)?;
                        n += 1;
                    }
                    Ok(())
                })?;
                return Ok(n);
            }
            Some(HashSource::Bytes(v)) => Some(v),
            None => None,
        };
        if let Some(value) = v
            && expiry::timed(v)
        {
            return expiry::visit_hash_fields(value, self.0.native_time_millis(), |k, v, _| {
                visit(k, v)
            });
        }
        let mut data = Ordered::open(v, HASH)?.pack;
        for _ in 0..data.count {
            visit(data.one()?, ordered::hash_value(&mut data, true)?)?;
        }
        data.done()?;
        Ok(data.count)
    }
    pub fn hgetall(&self, key: &[u8]) -> io::Result<Vec<(Vec<u8>, Vec<u8>)>> {
        let mut fields = Vec::new();
        self.visit_hgetall(key, |f, v| {
            fields.push((f.to_vec(), v.to_vec()));
            Ok(())
        })?;
        Ok(fields)
    }
}

impl<B: NativeBackend> Native<B> {
    pub fn hread_fields<R>(
        &self,
        key: &[u8],
        fields: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        let mut read = Some(read);
        let result = self.0.native_hash_read(key, |source| {
            let raw = match source {
                Some(HashSource::Resident(h)) => {
                    let now = self.0.native_time_millis();
                    let mut values = smallvec::SmallVec::<[_; 8]>::new();
                    for k in fields {
                        let f = h.field(k);
                        if f.is_some_and(|(_, at)| field_expiry::expired(at, now)) {
                            return Ok(None);
                        }
                        values.push(f.map(|x| x.0));
                    }
                    return Ok(Some(read.take().unwrap()(&values)));
                }
                Some(HashSource::Bytes(v)) => Some(v),
                None => None,
            };
            if expiry::timed(raw) {
                let now = self.0.native_time_millis();
                let values = fields
                    .iter()
                    .map(|name| expiry::find_raw(raw, name))
                    .collect::<io::Result<Vec<_>>>()?;
                if values.iter().flatten().any(|field| field.expired(now)) {
                    return Ok(None);
                }
                let values: smallvec::SmallVec<[_; 8]> =
                    values.iter().map(|field| field.map(|f| f.value)).collect();
                return Ok(Some(read.take().unwrap()(&values)));
            }
            let table = Ordered::open(raw, HASH)?;
            let values = fields
                .iter()
                .map(|name| table.find::<2>(name).map(|r| r.map(|[_, v]| v)))
                .collect::<io::Result<Vec<_>>>()?;
            Ok(Some(read.take().unwrap()(&values)))
        })?;
        match result {
            Some(result) => Ok(result),
            None => self.hread_reclaim(key, fields, read.take().unwrap()),
        }
    }
    fn visible_for_edit(&self, at: u64) -> bool {
        at == 0 || at >= field_expiry::lazy_now(&self.0)
    }
    fn edit_target<'a>(
        &self,
        raw: Option<&'a [u8]>,
        field: &[u8],
    ) -> io::Result<(expiry::Fields<'a>, bool)> {
        let mut map = expiry::fields(raw)?;
        let expired = map
            .get(field)
            .is_some_and(|f| !self.visible_for_edit(f.expires));
        if expired {
            map.remove(field);
        }
        let recreated = expired && map.is_empty();
        Ok((map, recreated))
    }
    pub fn hset_nx(&self, key: &[u8], field: &[u8], value: &[u8]) -> io::Result<bool> {
        if let Some(r) = self.resident_edit(key, |h| {
            if h.field(field)
                .is_some_and(|(_, at)| self.visible_for_edit(at))
            {
                return Ok((FieldEdits::new(), false));
            }
            Ok((
                smallvec::smallvec![(field.to_vec(), FieldState::Value(value.to_vec(), 0))],
                true,
            ))
        }) {
            return r;
        }
        self.edit_hash(key, super::WriteIntent::HashFields(&[field]), |raw| {
            if expiry::timed(raw) {
                let (mut map, recreated) = self.edit_target(raw, field)?;
                if map.contains_key(field) {
                    return Ok((Change::Keep, false, false));
                }
                map.insert(field, expiry::Field { value, expires: 0 });
                return Ok((expiry::write_fields(map)?, true, recreated));
            }
            let table = Ordered::open(raw, HASH)?;
            if table.find::<2>(field)?.is_some() {
                return Ok((Change::Keep, false, false));
            }
            let (change, _) = table.edit_one(HASH, field, Some([field, value]))?;
            Ok((change, true, false))
        })
    }
    pub fn htransform<R>(
        &self,
        key: &[u8],
        field: &[u8],
        edit: impl FnOnce(Option<&[u8]>) -> io::Result<(Vec<u8>, R)>,
    ) -> io::Result<R> {
        let mut f = Some(edit);
        if let Some(r) = self.resident_edit(key, |h| {
            let prev = h.field(field).filter(|&(_, at)| self.visible_for_edit(at));
            let (v, r) = f.take().unwrap()(prev.map(|f| f.0))?;
            Ok((
                smallvec::smallvec![(
                    field.to_vec(),
                    FieldState::Value(v, prev.map_or(0, |f| f.1))
                )],
                r,
            ))
        }) {
            return r;
        }
        let edit = f.unwrap();
        self.0
            .native_indexed_byte_edit(key, super::WriteIntent::HashFields(&[field]), |entry| {
                let raw = entry.map(|e| e.value);
                let deadline = entry.and_then(|e| e.expires_at);
                if expiry::timed(raw) {
                    let (mut map, recreated) = self.edit_target(raw, field)?;
                    let old = map.get(field).copied();
                    let (value, result) = edit(old.map(|f| f.value))?;
                    map.insert(
                        field,
                        expiry::Field {
                            value: &value,
                            expires: old.map_or(0, |f| f.expires),
                        },
                    );
                    let mut change = expiry::write_fields(map)?;
                    if !recreated && let Change::Put { expires_at, .. } = &mut change {
                        *expires_at = deadline;
                    }
                    return Ok((change.into(), result));
                }
                let table = Ordered::open(raw, HASH)?;
                let old = table.find::<2>(field)?.map(|[_, v]| v);
                let (value, result) = edit(old)?;
                let mut update = if let (Some(bytes), Some(previous)) = (raw, old) {
                    table.replace_value(bytes, previous, &value)?.into_edit()?
                } else {
                    table
                        .edit_one(HASH, field, Some([field, value.as_slice()]))?
                        .0
                        .into()
                };
                if let crate::ByteEdit::Value(Change::Put { expires_at, .. }) = &mut update {
                    *expires_at = deadline;
                }
                Ok((update, result))
            })
    }
}
