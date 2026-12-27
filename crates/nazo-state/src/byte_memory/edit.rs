use super::{ByteStore, Table, table::Bucket, transaction::RowChange};
use crate::{ByteEdit, BytePatch, Change, EntryRef};
use std::io;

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
        let edit;
        let result;
        let mut retired = None;
        let route = self.write_route(key);
        let table = self.shards[route.1].table.prepare();
        let located = table.locate(route.0, key, crate::time::Instant::now);
        let bucket = located.map(|(bucket, _)| bucket);
        let entry = located.and_then(|(_, entry)| entry);
        (edit, result) = prepare(entry, located.is_some() && entry.is_none())?;
        if let ByteEdit::Patch(patch) = &edit {
            let entry = entry.ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "byte patch requires a live value",
                )
            })?;
            patch.validate(entry.value)?;
        }
        let no_evict = entry.is_some_and(|row| row.no_evict);
        commit(entry, &edit)?;
        match edit {
            ByteEdit::Value(Change::Keep) => drop(table),
            // Same extent, reservation and deadline: transfer ownership without
            // changing any table totals. Retire the predecessor outside the lock.
            ByteEdit::Value(Change::Put {
                mut value,
                expires_at,
            }) if entry
                .is_some_and(|r| r.expires_at == expires_at && r.value.len() == value.len())
                && matches!(bucket, Some(Bucket::Heap(i)) if table.heap_capacity(i)==value.capacity() && !table.is_container(Bucket::Heap(i))) =>
            {
                let Some(Bucket::Heap(i)) = bucket else {
                    unreachable!()
                };
                table.exchange_equal(self, key, i, &mut value);
                retired = Some(super::table::Payload::Raw(value));
            }
            ByteEdit::Value(change) => {
                let mut table = table.track();
                retired = self.apply_change(
                    &mut table,
                    route,
                    key,
                    bucket,
                    RowChange::Value(change).inherit(no_evict),
                )?;
            }
            ByteEdit::Patch(patch) => {
                retired = table.patch(
                    self,
                    key,
                    bucket.expect("validated live byte patch"),
                    &patch,
                );
            }
        }

        drop(retired);
        Ok(result)
    }

    // Both direct edits and transaction publication must notify consumers of
    // the committed bytes. Borrow the prepared buffer so the direct path still
    // releases it after the original write guard.
    #[inline(always)]
    pub(super) fn apply_patch(
        &self,
        table: &mut Table,
        key: &[u8],
        bucket: Bucket,
        patch: &BytePatch,
    ) -> Option<super::table::RetiredPayload> {
        if patch.is_empty() {
            return None;
        }
        let retired = table.detach_for_patch(bucket);
        patch.apply_validated(table.value_mut(bucket));
        self.finish_patch(table, key, bucket);
        retired
    }
    pub(super) fn finish_patch(&self, table: &mut Table, key: &[u8], bucket: Bucket) {
        table.modified(bucket);
        table.touch(key);
        let value = table.physical_entry(bucket).value;
        self.note_search_catalog(key, Some(value));
        if crate::native::has_subexpiry(value) {
            self.note_subexpiry(key);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/byte_memory/edit.rs"]
mod tests;
