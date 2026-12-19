//! Stable ownership of the persisted document-index namespace. The physical
//! format survives builds that do not contain the query engine.

/// The catalog is outside every logical database namespace.
pub const SEARCH: &[u8] = b"\xffFT";

pub fn search_metadata(key: &[u8]) -> bool {
    key == SEARCH || key.len() == 8 && (key.starts_with(b"\xffFD") || key.starts_with(b"\xffFC"))
}

/// A capability admission failure, distinct from a storage I/O failure.
#[derive(Debug)]
pub struct MissingSearch;
impl std::fmt::Display for MissingSearch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("search capability required to mutate a document while a persisted index catalog is present")
    }
}
impl std::error::Error for MissingSearch {}

pub fn missing_search(error: &std::io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.is::<MissingSearch>())
}

mod absent {
    use crate::{ByteEdit, Change, EntryRef, TransactionEdit};
    use std::io;

    fn document(value: &[u8]) -> bool {
        matches!(value, [0xff, b'h' | b'H' | b'e' | b'E' | b'j', ..])
    }

    fn reject() -> io::Error {
        io::Error::new(io::ErrorKind::Unsupported, super::MissingSearch)
    }

    /// Run under the source write guard, before any journal or publication.
    /// A reduced build cannot decode prefixes or moved document bindings. It
    /// therefore conservatively protects all HASH/JSON documents while an
    /// opaque catalog is present; unrelated native types remain writable.
    pub fn change<T: AsRef<[u8]>>(
        present: bool,
        key: &[u8],
        old: Option<EntryRef<'_, [u8]>>,
        change: &Change<T>,
    ) -> io::Result<()> {
        if !present || matches!(change, Change::Keep) {
            return Ok(());
        }
        if super::search_metadata(key)
            || old.is_some_and(|row| document(row.value))
            || matches!(change, Change::Put { value, .. } if document(value.as_ref()))
        {
            return Err(reject());
        }
        Ok(())
    }

    /// Borrowed replacement admission also serves the permanent-put queue.
    /// Its caller owns the final source guard and supplies the latest accepted
    /// predecessor, including earlier physical writes in the same group.
    #[cfg(all(feature = "persistence", not(feature = "search")))]
    pub(crate) fn put(
        present: bool,
        key: &[u8],
        old: Option<&[u8]>,
        value: &[u8],
    ) -> io::Result<()> {
        if present && (super::search_metadata(key) || old.is_some_and(document) || document(value))
        {
            Err(reject())
        } else {
            Ok(())
        }
    }

    pub fn edit(
        present: bool,
        key: &[u8],
        old: Option<EntryRef<'_, [u8]>>,
        edit: &TransactionEdit,
    ) -> io::Result<()> {
        match edit {
            TransactionEdit::ContainerDelta(_) => Err(reject()),
            TransactionEdit::Value(value) => change(present, key, old, value),
            TransactionEdit::Put { value, .. } => {
                if present
                    && (super::search_metadata(key)
                        || old.is_some_and(|row| document(row.value))
                        || document(value))
                {
                    return Err(reject());
                }
                Ok(())
            }
            TransactionEdit::Patch { patch, .. } => {
                if present
                    && !patch.is_empty()
                    && (super::search_metadata(key) || old.is_some_and(|row| document(row.value)))
                {
                    return Err(reject());
                }
                Ok(())
            }
            // These edits do not change the logical document projection.
            TransactionEdit::Metadata { .. }
            | TransactionEdit::Touch
            | TransactionEdit::Expiration(_)
            | TransactionEdit::Representation { .. } => Ok(()),
        }
    }

    pub fn bytes(
        present: bool,
        key: &[u8],
        old: Option<EntryRef<'_, [u8]>>,
        edit: &ByteEdit,
    ) -> io::Result<()> {
        match edit {
            ByteEdit::Value(value) => change(present, key, old, value),
            ByteEdit::Patch(patch) => {
                if present
                    && !patch.is_empty()
                    && (super::search_metadata(key) || old.is_some_and(|row| document(row.value)))
                {
                    return Err(reject());
                }
                Ok(())
            }
        }
    }

    pub fn batch(
        present: bool,
        keys: &[&[u8]],
        rows: &[Option<EntryRef<'_, [u8]>>],
        edits: &[TransactionEdit],
    ) -> io::Result<()> {
        if present {
            for ((key, row), next) in keys.iter().zip(rows).zip(edits) {
                edit(true, key, *row, next)?;
            }
        }
        Ok(())
    }
}

#[cfg(all(feature = "persistence", not(feature = "search")))]
pub(crate) use absent::put;
pub use absent::{batch, bytes, change, edit};

/// Execute a transaction for a caller without Search capability. Keep this
/// independent of the core's features: Cargo may unify them across consumers.
pub fn transaction<B: super::NativeBackend + ?Sized, R>(
    backend: &B,
    keys: &[&[u8]],
    run: impl FnOnce(
        &[Option<crate::EntryRef<'_, [u8]>>],
    ) -> std::io::Result<(Vec<crate::TransactionEdit>, R)>,
) -> std::io::Result<R> {
    backend.native_transaction(keys, |rows| {
        let (edits, result) = run(rows)?;
        batch(backend.native_opaque_search_catalog(), keys, rows, &edits)?;
        Ok((edits, result))
    })
}

/// Borrowed document admission shares the backend's existing write guard.
/// Keeping the check inside the callback also orders it against snapshot
/// replacement; a preliminary flag read alone would be a time-of-check race.
pub fn borrowed_update<'a, B: super::NativeBackend + ?Sized, R>(
    backend: &B,
    key: &[u8],
    run: impl FnOnce(Option<crate::EntryRef<'_, [u8]>>) -> (crate::Change<&'a [u8]>, R),
) -> std::io::Result<R> {
    backend.native_update_borrowed(key, |row| {
        let (next, result) = run(row);
        match change(backend.native_opaque_search_catalog(), key, row, &next) {
            Ok(()) => (next, Ok(result)),
            Err(error) => (crate::Change::Keep, Err(error)),
        }
    })?
}

/// Reject the document edit without cancelling the business lookup. A Keep
/// still lets the backend reclaim an expired row when lazy expiry is enabled.
pub fn byte_edit<B: super::NativeBackend + ?Sized, R>(
    backend: &B,
    key: &[u8],
    intent: super::WriteIntent<'_>,
    prepare: impl FnOnce(Option<crate::EntryRef<'_, [u8]>>) -> std::io::Result<(crate::ByteEdit, R)>,
) -> std::io::Result<R> {
    backend.native_byte_edit(key, intent, |row| {
        let (next, result) = prepare(row)?;
        Ok(
            match bytes(backend.native_opaque_search_catalog(), key, row, &next) {
                Ok(()) => (next, Ok(result)),
                Err(error) => (crate::Change::Keep.into(), Err(error)),
            },
        )
    })?
}

/// Validate logical changes while the caller owns the whole keyspace scope.
/// Raw snapshot restoration and a deliberate FLUSH use the raw scope API.
pub fn scope(
    read: &dyn crate::TransactionRead,
    edits: &[(Vec<u8>, crate::TransactionEdit)],
) -> std::io::Result<()> {
    let (catalog, expired) = read.observed_entry(SEARCH);
    if catalog.is_some() || expired {
        for (key, next) in edits {
            edit(true, key, read.entry(key), next)?;
        }
    }
    Ok(())
}
