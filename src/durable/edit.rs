use super::{Bytes, Operation, PersistentStore, operation};
use crate::{ByteEdit, Change, EntryRef};
use smallvec::SmallVec;
use std::io;

impl<const SYNC: bool> PersistentStore<SYNC> {
    /// Commit a prepared byte edit before publishing it under its shard guard.
    /// Fixed-length patches reuse the ordinary checksummed field-redo WAL.
    pub fn edit_bytes<R>(
        &self,
        key: &[u8],
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(ByteEdit, R)>,
    ) -> io::Result<R> {
        self.edit_bytes_observed(key, |entry, _| prepare(entry))
    }

    pub(crate) fn edit_bytes_observed<R>(
        &self,
        key: &[u8],
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>, bool) -> io::Result<(ByteEdit, R)>,
    ) -> io::Result<R> {
        self.healthy()?;
        let result = self.inner.edit_bytes_after(
            key,
            |entry, expired| {
                self.healthy()?;
                prepare(entry, expired)
            },
            |entry, edit| {
                self.healthy()?;
                match edit {
                    ByteEdit::Value(change @ Change::Put { value, .. })
                        if matches!(
                            value.as_slice(),
                            [crate::native::ESC, b'h' | b'H' | b'e' | b'E' | b'z', ..]
                        ) =>
                    {
                        if let Some(op) =
                            self.update_operation(key, entry, change, || self.times())?
                        {
                            self.append(&[op])?
                        }
                        Ok(())
                    }
                    ByteEdit::Value(change) => self.append_change_with_metadata(
                        key,
                        change,
                        entry.is_some_and(|row| row.no_evict),
                    ),
                    ByteEdit::Patch(patch) if patch.is_empty() => Ok(()),
                    ByteEdit::Patch(patch) => {
                        let entry = entry.expect("validated byte patch predecessor");
                        if matches!(entry.value, [crate::native::ESC, b'e' | b'E', ..])
                            && (entry.expires_at.is_none() || self.fixed_deadline_mapping())
                            && let Some((field, until)) =
                                crate::native::ordered::deadline_effect(entry.value, patch)
                        {
                            let mut edits = crate::native::FieldEdits::new();
                            edits.push((
                                field.to_vec(),
                                crate::native::FieldState::Expiration(until),
                            ));
                            let len = entry.value.len();
                            return self.append_hash(
                                key,
                                &edits,
                                len,
                                len,
                                entry.expires_at,
                                entry.no_evict,
                            );
                        }
                        if matches!(
                            entry.value,
                            [crate::native::ESC, b'h' | b'H' | b'e' | b'E' | b'z', ..]
                        ) {
                            let mut value = entry.value.to_vec();
                            patch.apply_validated(&mut value);
                            let change = Change::Put {
                                value,
                                expires_at: entry.expires_at,
                            };
                            if let Some(op) =
                                self.update_operation(key, Some(entry), &change, || self.times())?
                            {
                                self.append(&[op])?
                            }
                            return Ok(());
                        }
                        // A relative wall-clock mapping cannot prove that an
                        // expired predecessor survives at every restart time.
                        // Preserve the existing full-image contract in that mode.
                        if entry.expires_at.is_some() && !self.fixed_deadline_mapping() {
                            let mut value = entry.value.to_vec();
                            patch.apply_validated(&mut value);
                            return self.append_change_with_metadata(
                                key,
                                &Change::Put {
                                    value,
                                    expires_at: entry.expires_at,
                                },
                                entry.no_evict,
                            );
                        }
                        let change = Change::Put {
                            value: entry.value,
                            expires_at: entry.expires_at,
                        };
                        let template = operation(key, &change, || self.times())?
                            .expect("byte patch changes a live value");
                        let Operation::Put { expires_at, .. } = template else {
                            return self.append(&[template]);
                        };
                        let operations: SmallVec<[_; 3]> = patch
                            .segments()
                            .map(|(offset, bytes)| match expires_at {
                                Some(expires_at) => Operation::TimedField {
                                    key: Bytes(key),
                                    offset,
                                    expires_at,
                                    bytes: Bytes(bytes),
                                },
                                None => Operation::Field {
                                    key: Bytes(key),
                                    offset,
                                    bytes: Bytes(bytes),
                                },
                            })
                            .collect();
                        self.append(&operations)
                    }
                }
            },
        )?;
        self.healthy()?;
        Ok(result)
    }
}
