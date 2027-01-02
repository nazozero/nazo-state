//! Result content belongs to the connection's selected database. It is separate
//! from the immutable columns that selected and ranked an index posting.
use crate::engine::Engine;
use nazo_state::{
    DatabaseId,
    native::search::{DocumentKind, document_field, document_fields_where, document_is_live},
};
use std::io;

pub(super) type Fields = nazo_state::native::search::DocumentFields;

pub(super) fn at(db: &impl Engine) -> u64 {
    crate::engine::epoch_millis(db.command_time()).map_or(0, |ms| ms.min(u64::MAX as u128) as u64)
}

pub(super) fn read(
    db: &impl Engine,
    id: DatabaseId,
    kind: DocumentKind,
    name: &[u8],
) -> io::Result<Option<Fields>> {
    read_selected(db, id, kind, name, None)
}

fn read_selected(
    db: &impl Engine,
    id: DatabaseId,
    kind: DocumentKind,
    name: &[u8],
    selected: Option<&std::collections::BTreeSet<&[u8]>>,
) -> io::Result<Option<Fields>> {
    let now = at(db);
    id.with_key(name, |physical| {
        db.index_projection_get(physical, |raw| {
            raw.map(|raw| {
                document_fields_where(kind, raw, now, |name| {
                    selected.is_none_or(|s| s.contains(name))
                })
            })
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

pub(super) fn project_schema(
    db: &impl Engine,
    schema: &nazo_state::native::search::Schema,
    physical: &[u8],
    dialect: u8,
    columns: &[&[u8]],
    mut emit: impl FnMut(&[u8], super::expression::Value<'static>) -> io::Result<()>,
) -> io::Result<()> {
    let now = at(db);
    db.index_projection_get(physical, |raw| {
        let Some(raw) = raw else { return Ok(()) };
        for &name in columns {
            if let Some(value) = document_field(schema, raw, now, name, dialect)? {
                emit(name, value)?;
            }
        }
        Ok(())
    })?
}

pub(super) fn load(
    db: &impl Engine,
    id: DatabaseId,
    kind: DocumentKind,
    hit: &nazo_state::native::search::SearchMatch<'_>,
    selected: Option<&std::collections::BTreeSet<&[u8]>>,
) -> io::Result<Option<Fields>> {
    if hit.load_failed() {
        return Ok(None);
    }
    let content = read_selected(db, id, kind, hit.name, selected)?;
    if content.is_none() {
        hit.mark_load_failed();
    }
    Ok(content)
}
