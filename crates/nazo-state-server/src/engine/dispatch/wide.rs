//! Commands with many arguments can still fit one atomic storage operation
//! when keys repeat. Build the distinct-key map only on this slow path.
use super::{Args, Engine, OK, ReadReply, int};
use crate::commands::Adapter;
use nazo_state::{
    Change,
    native::{Native, NativeBackend},
};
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
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<()> {
    if !mget && db.is_staged() && db.set_backend().is_some() {
        int(out, super::exists(db, a)?);
        return Ok(());
    }
    if !mget {
        int(
            out,
            db.count_existing(&a.tail(1).collect::<Vec<_>>())? as i64,
        );
        return Ok(());
    }
    let (names, index) = unique(a.tail(1));
    Native::new(Adapter(db)).mread(&names, |rows| {
        let expanded: Vec<_> = a.tail(1).map(|k| rows[index[k]]).collect();
        emit(out, ReadReply::Array(&expanded));
    })
}
pub(super) fn remove<E: Engine>(db: &E, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    #[cfg(feature = "disk")]
    if E::DISK {
        int(out, db.remove_many(a.tail(1))? as i64);
        return Ok(());
    }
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
    int(out, count as i64);
    Ok(())
}
pub(super) fn set<E: Engine>(db: &E, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    let mut slots = HashMap::new();
    let mut pairs = Vec::new();
    for i in (1..a.len()).step_by(2) {
        let pair = (a.at(i), a.at(i + 1));
        match slots.entry(pair.0) {
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(pairs.len());
                pairs.push(pair);
            }
            std::collections::hash_map::Entry::Occupied(slot) => pairs[*slot.get()] = pair,
        }
    }
    if pairs.len() > nazo_state::MAX_WRITE_KEYS && !Adapter::<E>::WIDE_PUTS {
        pairs.sort_unstable_by_key(|pair| pair.0);
    }
    Native::new(Adapter(db)).mset(&pairs)?;
    out.extend_from_slice(OK);
    Ok(())
}
