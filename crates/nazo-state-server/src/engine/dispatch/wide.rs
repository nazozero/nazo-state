//! Commands with many arguments can still fit one atomic storage operation
//! when keys repeat. Build the distinct-key map only on this slow path.
use super::{Args, Engine, OK, ReadReply, int};
use nazo_state::{Change, native::Native};
use std::{collections::HashMap, io};

type DistinctKeys<'a> = (Vec<&'a [u8]>, HashMap<&'a [u8], usize>);

fn unique<'a>(keys: impl Iterator<Item = &'a [u8]>) -> DistinctKeys<'a> {
    let mut index = HashMap::new();
    let mut names = Vec::new();
    for key in keys {
        if let std::collections::hash_map::Entry::Vacant(entry) = index.entry(key) {
            entry.insert(names.len());
            names.push(key);
        }
    }
    (names, index)
}

pub(super) fn read<E: Engine>(
    db: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    mget: bool,
    typed: bool,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<()> {
    if !mget && db.is_staged() && db.set_backend().is_some() {
        let count = super::exists(db, a)?;
        #[cfg(feature = "lua")]
        if typed {
            emit(out, ReadReply::Integer(count));
            return Ok(());
        }
        int(out, count);
        return Ok(());
    }
    let _ = typed;
    let (names, index) = unique(a.tail(1));
    if mget {
        Native::new(crate::commands::Adapter(db)).mread(&names, |rows| {
            let expanded: Vec<_> = a.tail(1).map(|k| rows[index[k]]).collect();
            emit(out, ReadReply::Array(&expanded));
        })
    } else {
        db.read_many_dyn(&names, |rows| {
            let count = a.tail(1).filter(|k| rows[index[k]].is_some()).count();
            #[cfg(feature = "lua")]
            if typed {
                emit(out, ReadReply::Integer(count as i64));
                return;
            }
            int(out, count as i64);
        })
    }
}
pub(super) fn remove(
    db: &impl Engine,
    a: Args<'_>,
    out: &mut Vec<u8>,
    typed: bool,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<()> {
    let (names, _) = unique(a.tail(1));
    let count = db.indexed_commit(&names, |original| {
        let count = original.iter().filter(|row| row.is_some()).count();
        let changes = original
            .iter()
            .map(|row| {
                if row.is_some() {
                    Change::Delete
                } else {
                    Change::Keep
                }
                .into()
            })
            .collect();
        Ok((changes, count))
    })?;
    #[cfg(feature = "lua")]
    if typed {
        emit(out, ReadReply::Integer(count as i64));
        return Ok(());
    }
    let _ = (typed, emit);
    int(out, count as i64);
    Ok(())
}
pub(super) fn set(
    db: &impl Engine,
    a: Args<'_>,
    out: &mut Vec<u8>,
    typed: bool,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<()> {
    let (names, index) = unique(a.tail(1).step_by(2));
    let mut pairs: Vec<_> = names.into_iter().map(|name| (name, &[][..])).collect();
    for i in (1..a.len()).step_by(2) {
        pairs[index[a.at(i)]].1 = a.at(i + 1);
    }
    Native::new(crate::commands::Adapter(db)).mset(&pairs)?;
    #[cfg(feature = "lua")]
    if typed {
        emit(out, ReadReply::Status(b"OK"));
        return Ok(());
    }
    let _ = (typed, emit);
    out.extend_from_slice(OK);
    Ok(())
}
