//! Result content belongs to the connection's selected database. It is separate
//! from the immutable columns that selected and ranked an index posting.
use crate::engine::Engine;
use nazo_state::{
    DatabaseId,
    native::search::{DocumentKind, document_fields},
};
use std::io;

pub(super) type Fields = nazo_state::native::search::DocumentFields;

pub(super) fn read(
    db: &impl Engine,
    id: DatabaseId,
    kind: DocumentKind,
    name: &[u8],
) -> io::Result<Option<Fields>> {
    let now = crate::engine::clock()
        .sample_at(db.command_time())
        .and_then(|(wall, _)| wall.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |elapsed| {
            elapsed.as_millis().min(u64::MAX as u128) as u64
        });
    id.with_key(name, |physical| {
        db.get(physical, |raw| {
            raw.map(|raw| document_fields(kind, raw, now))
                .transpose()
                .map(Option::flatten)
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
