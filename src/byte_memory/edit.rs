use super::{ByteStore, Table, table::Bucket, transaction::RowChange};
use crate::{ByteEdit, BytePatch, Change, EntryRef};
use std::{io, time::Instant};

impl ByteStore {
    /// Prepare and publish a byte edit under the original shard write guard.
    /// An error leaves the row unchanged. Callbacks must not re-enter the store.
    pub fn edit_bytes<R>(
        &self,
        key: &[u8],
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(ByteEdit, R)>,
    ) -> io::Result<R> {
        self.edit_bytes_after(key, |entry, _| prepare(entry), |_, _| Ok(()))
    }

    pub(crate) fn edit_bytes_after<R>(
        &self,
        key: &[u8],
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>, bool) -> io::Result<(ByteEdit, R)>,
        commit: impl FnOnce(Option<EntryRef<'_, [u8]>>, &ByteEdit) -> io::Result<()>,
    ) -> io::Result<R> {
        // User results, prepared buffers and retired values outlive the guard
        // even when validation, journal submission or unwinding fails.
        let mut staged = None;
        let mut result = None;
        let mut retired = None;
        let route = self.write_route(key);
        let mut table = self.shards[route.1].table.write();
        let located = table.locate(route.0, key, Instant::now);
        let bucket = located.map(|(bucket, _)| bucket);
        let entry = located.and_then(|(_, entry)| entry);
        let (edit, value) = prepare(entry, located.is_some() && entry.is_none())?;
        let _ = result.insert(value);
        let edit = staged.insert(edit);
        if let ByteEdit::Patch(patch) = edit {
            let entry = entry.ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "byte patch requires a live value",
                )
            })?;
            patch.validate(entry.value)?;
        }
        let no_evict = entry.is_some_and(|row| row.no_evict);
        commit(entry, edit)?;
        match edit {
            ByteEdit::Value(change) => {
                retired = self.apply_change(
                    &mut table,
                    route,
                    key,
                    bucket,
                    RowChange::Value(std::mem::replace(change, Change::Keep)).inherit(no_evict),
                );
            }
            ByteEdit::Patch(patch) => {
                self.apply_patch(
                    &mut table,
                    key,
                    bucket.expect("validated live byte patch"),
                    patch,
                );
            }
        }
        drop(table);
        drop(retired);
        drop(staged);
        Ok(result.take().unwrap())
    }

    // Both direct edits and transaction publication must notify consumers of
    // the committed bytes. Borrow the prepared buffer so the direct path still
    // releases it after the original write guard.
    pub(super) fn apply_patch(
        &self,
        table: &mut Table,
        key: &[u8],
        bucket: Bucket,
        patch: &BytePatch,
    ) {
        if patch.is_empty() {
            return;
        }
        table.modified(bucket);
        patch.apply_validated(table.value_mut(bucket));
        #[cfg(not(feature = "search"))]
        self.note_admission(key);
        table.touch(key);
        #[cfg(feature = "search")]
        self.note_search_catalog(key, Some(table.physical_entry(bucket).value));
        if crate::native::has_subexpiry(table.physical_entry(bucket).value) {
            self.note_subexpiry(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_patch_publishes_catalog_and_field_deadline_changes() {
        let store = ByteStore::new(4);
        let patch = |key: &[u8], offset, bytes: &[u8]| {
            store
                .edit_bytes(key, |entry| {
                    let mut patch = BytePatch::new(entry.unwrap().value.len());
                    patch.replace(offset, bytes)?;
                    Ok((ByteEdit::Patch(patch), ()))
                })
                .unwrap();
        };
        #[cfg(feature = "search")]
        {
            use crate::native::{Native, search::order::CATALOG};
            store.set(CATALOG, b"[[],[],[]]");
            patch(CATALOG, 0, b"{");
            // A malformed catalog must reject document mutation even when it
            // was changed through the generic byte API.
            assert!(Native::new(&store).hset(b"d:doc", b"f", b"v").is_err());
            assert!(store.get_owned(b"d:doc").is_none());
            patch(CATALOG, 0, b"[");
            assert_eq!(Native::new(&store).hset(b"d:doc", b"f", b"v").unwrap(), 1);
        }
        let Change::Put { value, .. } =
            crate::native::encode_hash_expirations([(&b"field"[..], &b"value"[..], Some(1))])
                .unwrap()
        else {
            panic!("a nonempty hash has a stored image");
        };
        store.set(b"expiring", &vec![b'x'; value.len()]);
        assert_eq!(store.sweep_native_expiry(&store, 1).unwrap(), 0);
        patch(b"expiring", 0, &value);
        assert_eq!(store.sweep_native_expiry(&store, 1).unwrap(), 1);
        assert!(store.get_owned(b"expiring").is_none());
    }
}
