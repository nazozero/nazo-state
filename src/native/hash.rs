use super::{
    Change, Native, NativeBackend, invalid,
    ordered::{self, Ordered},
    packed::Pack,
};
use std::{collections::BTreeMap, io};

const HASH: u8 = b'h';
fn all(data: Pack<'_>) -> io::Result<BTreeMap<&[u8], &[u8]>> {
    let mut items = data;
    let mut map = BTreeMap::new();
    for _ in 0..items.count {
        map.insert(items.one()?, items.one()?);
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
        self.0.native_read(key, |v| {
            if Ordered::is_indexed(v, HASH) {
                return Ok(f(
                    Ordered::find_indexed::<2>(v, HASH, field)?.map(|[_, value]| value)
                ));
            }
            let mut data = Pack::open(v, HASH)?;
            for _ in 0..data.count {
                let name = data.one()?;
                let value = data.one()?;
                if name == field {
                    return Ok(f(Some(value)));
                }
                if name > field {
                    break;
                }
            }
            Ok(f(None))
        })?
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
        self.edit(key, |v| {
            let old = Ordered::open(v, HASH)?;
            if let [(field, value)] = fields {
                return old.edit_one(HASH, field, Some([*field, *value]));
            }
            let mut map = all(old.pack)?;
            let before = map.len();
            let mut changed = false;
            for &(k, v) in fields {
                changed |= map.insert(k, v) != Some(v);
            }
            let added = map.len() - before;
            Ok((if changed { write(map)? } else { Change::Keep }, added))
        })
    }
    pub fn hlen(&self, key: &[u8]) -> io::Result<usize> {
        self.0
            .native_read(key, |v| Ok(Ordered::open(v, HASH)?.pack.count))?
    }
    pub fn hdel(&self, key: &[u8], fields: &[&[u8]]) -> io::Result<usize> {
        if fields.is_empty() {
            return Err(invalid("HDEL requires at least one field"));
        }
        self.edit(key, |v| {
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
            let mut data = Ordered::open(v, HASH)?.pack;
            for _ in 0..data.count {
                visit(data.one()?, data.one()?)?;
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
