//! Render only the requested keys and scores across the native boundary.
use super::{
    Reply, Store,
    commands::{invalid, number},
};
use nazo_state::native::{
    NativeBackend, format_float,
    search::{Indexes, ShardStamp, ShardVisit},
};
use std::io;

pub(super) fn invoke(
    indexes: &mut Indexes,
    db: &Store,
    method: &str,
    args: &[&[u8]],
) -> io::Result<Reply> {
    with_store!(db, store => {
        let backend = store.backend();
        execute(indexes, backend, method, args, |stamps, visit| {
            backend.index_snapshot(stamps, visit)
        })
    })
}

fn execute(
    indexes: &mut Indexes,
    db: &impl NativeBackend,
    method: &str,
    args: &[&[u8]],
    snapshot: impl FnOnce(&[ShardStamp], &mut ShardVisit<'_>) -> io::Result<Vec<ShardStamp>>,
) -> io::Result<Reply> {
    match (method, args) {
        ("ft.create", [name, source, prefix, fields @ ..]) => {
            indexes.create(db, name, source, prefix, fields)?;
            Ok(Reply::Null)
        }
        ("ft.drop", [name]) => {
            indexes.drop_index(db, name)?;
            Ok(Reply::Null)
        }
        ("ft.list", []) => Ok(Reply::List(
            Indexes::list(db)?.into_iter().map(Reply::Bytes).collect(),
        )),
        ("ft.search", [name, expression, page @ ..]) => {
            let (offset, limit) = match page {
                [] => (0, 10),
                [offset, limit] => (number(offset)?, number(limit)?),
                _ => return Err(invalid("expected offset and limit")),
            };
            let (total, hits) = indexes.search(db, name, expression, offset, limit, snapshot)?;
            let mut result = Vec::with_capacity(hits.len() + 1);
            result.push(Reply::Int(total as i64));
            result.extend(hits.into_iter().map(|hit| {
                Reply::List(vec![
                    Reply::Bytes(hit.name.to_vec()),
                    Reply::Text(format_float(hit.score).as_str().into()),
                ])
            }));
            Ok(Reply::List(result))
        }
        _ => Err(invalid("invalid search operation or arguments")),
    }
}
