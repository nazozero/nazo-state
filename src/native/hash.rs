pub(super) mod expiry;
mod import;
use super::{
    Change, Native, NativeBackend, invalid,
    ordered::{self, Ordered},
    packed::Pack,
};
pub use import::HashFieldset;
use std::{collections::BTreeMap, io};

const HASH: u8 = b'h';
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
        let result = self.0.native_read(key, |v| -> io::Result<Option<R>> {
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
        })??;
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
            let old = Ordered::open(v, HASH)?;
            if let [(field, value)] = fields {
                if let Some(raw) = v
                    && let Some([_, previous]) = old.find::<2>(field)?
                {
                    return Ok((old.replace_value(raw, previous, value)?, 0));
                }
                let (change, count) = old.edit_one(HASH, field, Some([*field, *value]))?;
                return Ok((change.into(), count));
            }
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
        self.0.native_read(key, |v| {
            if expiry::timed(v) {
                Ok(Ordered::open(v, b'e')?.pack.count)
            } else {
                Ok(Ordered::open(v, HASH)?.pack.count)
            }
        })?
    }
    pub fn hdel(&self, key: &[u8], fields: &[&[u8]]) -> io::Result<usize> {
        if fields.is_empty() {
            return Err(invalid("HDEL requires at least one field"));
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
        mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.0.native_read(key, |v| {
            if expiry::timed(v) {
                return expiry::visit(v, self.0.native_time_millis(), visit);
            }
            let mut data = Ordered::open(v, HASH)?.pack;
            for _ in 0..data.count {
                visit(data.one()?, ordered::hash_value(&mut data, true)?)?;
            }
            data.done()?;
            Ok(data.count)
        })?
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
        let result = self.0.native_read(key, |raw| -> io::Result<Option<R>> {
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
        })??;
        match result {
            Some(result) => Ok(result),
            None => self.hread_reclaim(key, fields, read.take().unwrap()),
        }
    }
    pub fn hset_nx(&self, key: &[u8], field: &[u8], value: &[u8]) -> io::Result<bool> {
        self.edit_hash(key, super::WriteIntent::HashFields(&[field]), |raw| {
            if expiry::timed(raw) {
                let mut map = expiry::fields(raw)?;
                let mut recreated = false;
                if self.0.native_lazy_expiry_enabled()
                    && map
                        .get(field)
                        .is_some_and(|f| f.expired(self.0.native_time_millis()))
                {
                    map.remove(field);
                    recreated = map.is_empty();
                }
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
        self.edit_hash(key, super::WriteIntent::HashFields(&[field]), |raw| {
            if expiry::timed(raw) {
                let mut map = expiry::fields(raw)?;
                let mut recreated = false;
                if self.0.native_lazy_expiry_enabled()
                    && map
                        .get(field)
                        .is_some_and(|f| f.expired(self.0.native_time_millis()))
                {
                    map.remove(field);
                    recreated = map.is_empty();
                }
                let old = map.get(field).copied();
                let (value, result) = edit(old.map(|f| f.value))?;
                map.insert(
                    field,
                    expiry::Field {
                        value: &value,
                        expires: old.map_or(0, |f| f.expires),
                    },
                );
                return Ok((expiry::write_fields(map)?, result, recreated));
            }
            let table = Ordered::open(raw, HASH)?;
            let old = table.find::<2>(field)?.map(|[_, v]| v);
            let (value, result) = edit(old)?;
            let (change, _) = table.edit_one(HASH, field, Some([field, value.as_slice()]))?;
            Ok((
                if matches!(change, Change::Keep) {
                    Change::set(raw.unwrap().to_vec())
                } else {
                    change
                },
                result,
                false,
            ))
        })
    }
}
