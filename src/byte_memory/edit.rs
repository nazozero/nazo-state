use super::{ByteStore, transaction::RowChange};
use crate::{ByteEdit, Change, EntryRef};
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
            ByteEdit::Patch(patch) if !patch.is_empty() => {
                table.modified(bucket.expect("validated live byte patch"));
                patch.apply_validated(table.value_mut(bucket.expect("validated live byte patch")));
                table.touch(key);
            }
            ByteEdit::Patch(_) => {}
        }
        drop(table);
        drop(retired);
        drop(staged);
        Ok(result.take().unwrap())
    }
}
