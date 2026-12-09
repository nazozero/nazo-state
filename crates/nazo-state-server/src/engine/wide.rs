//! Commands with many arguments can still fit one atomic storage operation
//! when keys repeat. Build the distinct-key map only on this slow path.
use super::{Args, Engine, OK, ReadReply, error, int};
use nazo_state::{MAX_READ_KEYS, MAX_WRITE_KEYS, native::Native};
use std::{collections::HashMap, io};

const LIMIT: &str = "-ERR too many distinct keys for one atomic operation";

type DistinctKeys<'a> = (Vec<&'a [u8]>, HashMap<&'a [u8], usize>);

fn unique<'a>(keys: impl Iterator<Item = &'a [u8]>, limit: usize) -> Option<DistinctKeys<'a>> {
    let mut index = HashMap::new();
    let mut names = Vec::new();
    for key in keys {
        if let std::collections::hash_map::Entry::Vacant(entry) = index.entry(key) {
            if names.len() == limit {
                return None;
            }
            entry.insert(names.len());
            names.push(key);
        }
    }
    Some((names, index))
}

pub(super) fn read<E: Engine>(
    db: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    mget: bool,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<()> {
    let Some((names, index)) = unique(a.tail(1), MAX_READ_KEYS) else {
        error(out, LIMIT);
        return Ok(());
    };
    if mget {
        Native::new(crate::commands::Adapter(db)).mread(&names, |rows| {
            let expanded: Vec<_> = a.tail(1).map(|k| rows[index[k]]).collect();
            emit(out, ReadReply::Array(&expanded));
        })
    } else {
        db.read_many_dyn(&names, |rows| {
            let count = a.tail(1).filter(|k| rows[index[k]].is_some()).count();
            int(out, count as i64);
        })
    }
}
pub(super) fn remove(db: &impl Engine, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    let Some((names, _)) = unique(a.tail(1), MAX_WRITE_KEYS) else {
        error(out, LIMIT);
        return Ok(());
    };
    int(out, db.remove_many(names.into_iter())? as i64);
    Ok(())
}
pub(super) fn set(db: &impl Engine, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    let Some((names, index)) = unique(a.tail(1).step_by(2), MAX_WRITE_KEYS) else {
        error(out, LIMIT);
        return Ok(());
    };
    let mut pairs: Vec<_> = names.into_iter().map(|name| (name, &[][..])).collect();
    for i in (1..a.len()).step_by(2) {
        pairs[index[a.at(i)]].1 = a.at(i + 1);
    }
    Native::new(crate::commands::Adapter(db)).mset(&pairs)?;
    out.extend_from_slice(OK);
    Ok(())
}
