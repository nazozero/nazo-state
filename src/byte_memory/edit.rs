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
        let located = table.locate(route.0, key, std::time::Instant::now);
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
                && matches!(bucket, Some(Bucket::Heap(i)) if table.heap_capacity(i)==value.capacity() && table.resident(Bucket::Heap(i)).is_none()) =>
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
                );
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
mod tests {
    use super::*;

    #[test]
    fn equal_heap_edit_retains_deadline_and_accounting_only_after_commit() {
        use std::time::{Duration, Instant};
        let store = ByteStore::new(4);
        let key = b"equal";
        let expires_at = Some(Instant::now() + Duration::from_secs(60));
        let put = |b| {
            ByteEdit::Value(Change::Put {
                value: vec![b; 512],
                expires_at,
            })
        };
        store.edit_bytes(key, |_| Ok((put(1), ()))).unwrap();
        let before = store.memory_usage();
        let rejected = store.edit_bytes_after(
            key,
            |_, _| Ok((put(2), ())),
            |_, _| Err(io::ErrorKind::Other.into()),
        );
        assert!(rejected.is_err());
        assert_eq!(store.get_owned(key), Some(vec![1; 512]));
        let next = vec![3; 512];
        let owner = next.as_ptr();
        store
            .edit_bytes(key, |_| {
                Ok((
                    ByteEdit::Value(Change::Put {
                        value: next,
                        expires_at,
                    }),
                    (),
                ))
            })
            .unwrap();
        store.read_entry(key, |row| {
            let row = row.unwrap();
            assert_eq!(row.value.as_ptr(), owner);
            assert_eq!(row.expires_at, expires_at);
            assert_eq!(row.value, &[3; 512]);
        });
        assert_eq!(before, store.memory_usage());
        store
            .edit_bytes(key, |_| Ok((Change::set(vec![4; 512]).into(), ())))
            .unwrap();
        store.read_entry(key, |row| assert!(row.unwrap().expires_at.is_none()));
    }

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
            store.set(CATALOG, b"[[],[],[],1]");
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
