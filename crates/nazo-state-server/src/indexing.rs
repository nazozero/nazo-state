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
pub(super) use nazo_state::native::search::order::borrowed_update;

type DynTxEdit<'a> =
    dyn FnMut(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<Vec<TransactionEdit>> + 'a;
type DynChangeEdit<'a> = dyn FnMut(Option<EntryRef<'_, [u8]>>) -> Change<Vec<u8>> + 'a;
type DynByteEdit<'a> = dyn FnMut(Option<EntryRef<'_, [u8]>>) -> io::Result<ByteEdit> + 'a;

fn run_tx_erased<R>(
    run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
    apply: impl FnOnce(&mut DynTxEdit<'_>) -> io::Result<()>,
) -> io::Result<R> {
    let mut run = Some(run);
    let mut result = None;
    apply(&mut |rows| {
        let (edits, value) = run.take().unwrap()(rows)?;
        result = Some(value);
        Ok(edits)
    })?;
    Ok(result.unwrap())
}

#[cfg(feature = "search")]
#[inline]
pub(super) fn move_between<B: NativeBackend + ?Sized, R>(
    backend: &B,
    keys: &[&[u8]],
    run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
) -> io::Result<R> {
    run_tx_erased(run, |edit| {
        nazo_state::native::search::order::move_between(backend, keys, |rows| Ok((edit(rows)?, ())))
    })
}

#[inline]
pub(super) fn transaction<B: NativeBackend + ?Sized, R>(
    backend: &B,
    keys: &[&[u8]],
    run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
) -> io::Result<R> {
    #[cfg(feature = "search")]
    {
        run_tx_erased(run, |edit| {
            backend.native_indexed_transaction(keys, |rows| Ok((edit(rows)?, ())))
        })
    }
    #[cfg(not(feature = "search"))]
    {
        run_tx_erased(run, |edit| {
            backend.native_transaction(keys, |rows| {
                let edits = edit(rows)?;
                nazo_state::native::catalog::batch(
                    backend.native_opaque_search_catalog(),
                    keys,
                    rows,
                    &edits,
                )?;
                Ok((edits, ()))
            })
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
        run_tx_erased(run, |edit| {
            backend.native_indexed_rename(keys, |rows| Ok((edit(rows)?, ())))
        })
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
    let mut run = Some(run);
    let mut result = None;
    let edit: &mut DynChangeEdit<'_> = &mut |row| {
        let (next, value) = run.take().unwrap()(row);
        result = Some(value);
        next
    };
    #[cfg(feature = "search")]
    {
        backend.native_indexed_update(key, intent, |row| (edit(row), ()))?;
        Ok(result.unwrap())
    }
    #[cfg(not(feature = "search"))]
    {
        let _ = intent;
        backend.native_update(key, |row| {
            let next = edit(row);
            match nazo_state::native::catalog::change(
                backend.native_opaque_search_catalog(),
                key,
                row,
                &next,
            ) {
                Ok(()) => (next, Ok(())),
                Err(error) => (Change::Keep, Err(error)),
            }
        })??;
        Ok(result.unwrap())
    }
}

#[inline]
pub(super) fn byte_edit<B: NativeBackend + ?Sized, R>(
    backend: &B,
    key: &[u8],
    intent: WriteIntent<'_>,
    run: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(ByteEdit, R)>,
) -> io::Result<R> {
    let mut run = Some(run);
    let mut result = None;
    let edit: &mut DynByteEdit<'_> = &mut |row| {
        let (next, value) = run.take().unwrap()(row)?;
        result = Some(value);
        Ok(next)
    };
    #[cfg(feature = "search")]
    {
        backend.native_indexed_byte_edit(key, intent, |row| Ok((edit(row)?, ())))?;
        Ok(result.unwrap())
    }
    #[cfg(not(feature = "search"))]
    {
        backend.native_byte_edit(key, intent, |row| {
            let next = edit(row)?;
            nazo_state::native::catalog::bytes(
                backend.native_opaque_search_catalog(),
                key,
                row,
                &next,
            )?;
            Ok((next, ()))
        })?;
        Ok(result.unwrap())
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
