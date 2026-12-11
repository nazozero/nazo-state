//! Service capability admission at the existing native write boundary. Cargo
//! feature unification may enable the core query engine for another consumer;
//! that must not grant an absent service capability permission to rewrite its
//! persisted document projections.
use nazo_state::native::{NativeBackend, WriteIntent};
use nazo_state::{ByteEdit, Change, EntryRef, TransactionEdit};
use std::io;

#[cfg(not(feature = "search"))]
pub(super) use nazo_state::native::catalog::borrowed_update;
#[cfg(feature = "search")]
pub(super) use nazo_state::native::search::order::{borrowed_update, move_between};

#[inline]
pub(super) fn transaction<B: NativeBackend + ?Sized, R>(
    backend: &B,
    keys: &[&[u8]],
    run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
) -> io::Result<R> {
    #[cfg(feature = "search")]
    {
        backend.native_indexed_transaction(keys, run)
    }
    #[cfg(not(feature = "search"))]
    {
        backend.native_transaction(keys, |rows| {
            let (edits, result) = run(rows)?;
            nazo_state::native::catalog::batch(
                backend.native_opaque_search_catalog(),
                keys,
                rows,
                &edits,
            )?;
            Ok((edits, result))
        })
    }
}

#[inline]
pub(super) fn rename<B: NativeBackend + ?Sized, R>(
    backend: &B,
    keys: &[&[u8]],
    run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
) -> io::Result<R> {
    #[cfg(feature = "search")]
    {
        backend.native_indexed_rename(keys, run)
    }
    #[cfg(not(feature = "search"))]
    {
        transaction(backend, keys, run)
    }
}

#[cfg(not(feature = "search"))]
pub(super) use transaction as move_between;

#[inline]
pub(super) fn update<B: NativeBackend + ?Sized, R>(
    backend: &B,
    key: &[u8],
    intent: WriteIntent<'_>,
    run: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
) -> io::Result<R> {
    #[cfg(feature = "search")]
    {
        backend.native_indexed_update(key, intent, run)
    }
    #[cfg(not(feature = "search"))]
    {
        let _ = intent;
        backend.native_update(key, |row| {
            let (next, result) = run(row);
            match nazo_state::native::catalog::change(
                backend.native_opaque_search_catalog(),
                key,
                row,
                &next,
            ) {
                Ok(()) => (next, Ok(result)),
                Err(error) => (Change::Keep, Err(error)),
            }
        })?
    }
}

#[inline]
pub(super) fn byte_edit<B: NativeBackend + ?Sized, R>(
    backend: &B,
    key: &[u8],
    intent: WriteIntent<'_>,
    run: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(ByteEdit, R)>,
) -> io::Result<R> {
    #[cfg(feature = "search")]
    {
        backend.native_indexed_byte_edit(key, intent, run)
    }
    #[cfg(not(feature = "search"))]
    {
        backend.native_byte_edit(key, intent, |row| {
            let (next, result) = run(row)?;
            nazo_state::native::catalog::bytes(
                backend.native_opaque_search_catalog(),
                key,
                row,
                &next,
            )?;
            Ok((next, result))
        })
    }
}

#[cfg(not(feature = "search"))]
pub(super) fn replace_many<B: NativeBackend + ?Sized>(
    backend: &B,
    entries: &[(&[u8], &[u8])],
) -> io::Result<()> {
    let values: std::collections::BTreeMap<_, _> = entries.iter().copied().collect();
    let keys: Vec<_> = values.keys().copied().collect();
    transaction(backend, &keys, |_| {
        Ok((
            values
                .values()
                .map(|value| Change::set(value.to_vec()).into())
                .collect(),
            (),
        ))
    })
}

#[cfg(not(feature = "search"))]
pub(super) fn remove_many<B: NativeBackend + ?Sized>(
    backend: &B,
    keys: &[&[u8]],
) -> io::Result<usize> {
    let unique: std::collections::BTreeSet<_> = keys.iter().copied().collect();
    let keys: Vec<_> = unique.into_iter().collect();
    transaction(backend, &keys, |rows| {
        let count = rows.iter().filter(|row| row.is_some()).count();
        let changes = rows
            .iter()
            .map(|row| {
                if row.is_some() {
                    Change::Delete.into()
                } else {
                    Change::Keep.into()
                }
            })
            .collect();
        Ok((changes, count))
    })
}

/// A missing semantic capability is a command error. It must not be reported as
/// failed storage or close an otherwise healthy connection.
#[cfg(not(feature = "search"))]
pub(super) fn reply<R>(
    result: io::Result<R>,
    out: &mut Vec<u8>,
    start: usize,
    rejected: R,
) -> io::Result<R> {
    match result {
        Err(error) if nazo_state::native::catalog::missing_search(&error) => {
            out.truncate(start);
            crate::commands::native_error(out, &error);
            Ok(rejected)
        }
        other => other,
    }
}
