//! Result content belongs to the connection's selected database. It is separate
//! from the immutable columns that selected and ranked an index posting.
use crate::engine::Engine;
use nazo_state::{
    DatabaseId,
    native::search::{DocumentKind, document_field, document_fields, document_is_live},
};
use std::io;

pub(super) type Fields = nazo_state::native::search::DocumentFields;

fn at(db: &impl Engine) -> u64 {
    crate::engine::clock()
        .sample_at(db.command_time())
        .and_then(|(wall, _)| wall.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |elapsed| {
            elapsed.as_millis().min(u64::MAX as u128) as u64
        })
}

pub(super) fn read(
    db: &impl Engine,
    id: DatabaseId,
    kind: DocumentKind,
    name: &[u8],
) -> io::Result<Option<Fields>> {
    read_bounded(db, id, kind, name, usize::MAX)
}

pub(super) fn read_bounded(
    db: &impl Engine,
    id: DatabaseId,
    kind: DocumentKind,
    name: &[u8],
    max_bytes: usize,
) -> io::Result<Option<Fields>> {
    let now = at(db);
    id.with_key(name, |physical| {
        db.index_projection_get(physical, |raw| {
            if raw.is_some_and(|raw| raw.len() > max_bytes) {
                return Err(super::invalid(
                    "ERR script document read exceeds work budget",
                ));
            }
            raw.map(|raw| document_fields(kind, raw, now))
                .transpose()
                .map(Option::flatten)
        })
    })?
}

pub(super) fn available(
    db: &impl Engine,
    id: DatabaseId,
    kind: DocumentKind,
    hit: &nazo_state::native::search::SearchMatch<'_>,
) -> io::Result<bool> {
    if hit.load_failed() {
        return Ok(false);
    }
    let now = at(db);
    let live = id.with_key(hit.name, |physical| {
        db.index_projection_get(physical, |raw| {
            raw.map_or(Ok(false), |raw| document_is_live(kind, raw, now))
        })
    })??;
    if !live {
        hit.mark_load_failed();
    }
    Ok(live)
}

pub(super) fn project(
    db: &impl Engine,
    id: DatabaseId,
    schema: &nazo_state::native::search::Schema,
    hit: &nazo_state::native::search::SearchMatch<'_>,
    field: &[u8],
    dialect: u8,
) -> io::Result<Option<super::expression::Value<'static>>> {
    let now = at(db);
    id.with_key(hit.name, |physical| {
        db.index_projection_get(physical, |raw| {
            raw.map_or(Ok(None), |raw| {
                document_field(schema, raw, now, field, dialect)
            })
        })
    })?
}

pub(super) fn load(
    db: &impl Engine,
    id: DatabaseId,
    kind: DocumentKind,
    hit: &nazo_state::native::search::SearchMatch<'_>,
) -> io::Result<Option<Fields>> {
    if hit.load_failed() {
        return Ok(None);
    }
    let content = read(db, id, kind, hit.name)?;
    if content.is_none() {
        hit.mark_load_failed();
    }
    Ok(content)
}
