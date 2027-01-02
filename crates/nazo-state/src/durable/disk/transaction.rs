//! A command may discover keys while running. Only rows requested by entry()
//! need storage for the duration of the callback. Visits stream one at a time.
use super::super::{WalOp, operation, put_operation};
use super::{
    Clock, DiskStore, Index,
    backend::{distinct, renewal},
    encode,
    index::Row,
};
use crate::{EntryRef, TransactionEdit, TransactionRead, TransactionVisitor};
use bumpalo::Bump;
use smallvec::SmallVec;
use std::{cell::OnceCell, io, time::Instant};

struct View<'a> {
    index: &'a Index,
    now: Instant,
    values: Bump,
    error: OnceCell<io::Error>,
}

impl TransactionRead for View<'_> {
    fn entry(&self, key: &[u8]) -> Row<'_> {
        // Infallible callers can only stage changes. Reject the entire edit
        // set before encoding, even when the caller handled a miss.
        self.try_entry(key).unwrap_or_else(|error| {
            let _ = self.error.set(error);
            None
        })
    }
    fn try_entry(&self, key: &[u8]) -> io::Result<Row<'_>> {
        let Some(pos) = self.index.observed(key, self.now) else {
            return Ok(None);
        };
        let bytes = self
            .values
            .try_alloc_slice_fill_copy(pos.len, 0u8)
            .map_err(|_| io::ErrorKind::OutOfMemory)?;
        pos.read(&self.index.file, bytes)?;
        Ok(Some(EntryRef::borrowed(bytes, pos.deadline)))
    }
    fn observed_entry(&self, key: &[u8]) -> (Row<'_>, bool) {
        (self.entry(key), self.expired(key))
    }
    fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        Ok(self.index.observed(key, self.now).map(|pos| pos.deadline))
    }
    fn expired(&self, key: &[u8]) -> bool {
        self.index.expired(key, self.now)
    }
    fn command_time(&self) -> Instant {
        self.now
    }
    fn visit(&self, visitor: &mut TransactionVisitor<'_>) -> io::Result<()> {
        self.visit_matching(&|_, _| true, visitor)
    }
    fn visit_live_types(&self, visitor: &mut crate::TypeVisitor<'_>) -> io::Result<()> {
        self.index
            .rows
            .live(self.now)
            .try_for_each(|(key, pos)| visitor(key, &pos.type_header()))
    }
    fn visit_matching(
        &self,
        include: &dyn Fn(&[u8], &[u8]) -> bool,
        visitor: &mut TransactionVisitor<'_>,
    ) -> io::Result<()> {
        self.index.rows.live(self.now).try_for_each(|(key, pos)| {
            if !include(key, &pos.type_header()) {
                return Ok(());
            }
            let value = pos.load(&self.index.file)?;
            visitor(key, EntryRef::borrowed(value.as_slice(), pos.deadline))
        })
    }
    fn visit_stored_keys(
        &self,
        visitor: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        for (key, _) in self.index.rows.table.iter() {
            visitor(key)?;
        }
        Ok(())
    }
}

type Edits<K, R> = (Vec<(K, TransactionEdit)>, R);

impl DiskStore {
    /// Discover rows and publish the resulting edits under the same writer guard.
    #[doc(hidden)]
    pub fn transaction_scope_with_publish<R>(
        &self,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<Edits<Vec<u8>, R>>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.commit_edits(
            |index, clock, returned| {
                let view = View {
                    index,
                    now: clock.mono,
                    values: Bump::new(),
                    error: OnceCell::new(),
                };
                let outcome = run(&view).map(|(edits, result)| {
                    *returned = Some(result);
                    edits
                });
                // A callback may have treated a failed read as a missing key.
                if let Some(error) = view.error.into_inner() {
                    return Err(error);
                }
                let edits = outcome?;
                distinct(edits.iter().map(|(key, _)| key.as_slice()))?;
                Ok(edits)
            },
            published,
        )
    }

    /// Observe expired predecessors and live data at a single instant.
    #[doc(hidden)]
    pub fn transaction_observed_with_publish<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Row<'_>], u64) -> io::Result<(Vec<TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        if keys.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::TooManyWriteKeys,
            ));
        }
        self.transaction_keys(
            keys,
            |rows, expired| {
                let mut mask = 0;
                for (i, row) in rows.iter().enumerate() {
                    if row.is_none() && expired(i) {
                        mask |= 1 << i;
                    }
                }
                edit(rows, mask)
            },
            published,
        )
    }

    pub(super) fn transaction_keys<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Row<'_>], &dyn Fn(usize) -> bool) -> io::Result<(Vec<TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        distinct(keys.iter().copied())?;
        // A failed load leaves the edit unused. Drop its captures after the
        // writer is released, just like the callback's returned value.
        let mut pending = Some(edit);
        self.commit_edits(
            |index, clock, returned| {
                let values = index.observed_many(keys, clock.mono)?;
                let rows: Vec<_> = values
                    .iter()
                    .map(|v| {
                        v.as_ref()
                            .map(|(b, at)| EntryRef::borrowed(b.as_slice(), *at))
                    })
                    .collect();
                let (edits, result) = pending.take().unwrap()(&rows, &|i| {
                    keys.get(i)
                        .is_some_and(|key| index.expired(key, clock.mono))
                })?;
                *returned = Some(result);
                TransactionEdit::validate(&edits, &rows)?;
                Ok(keys.iter().copied().zip(edits).collect())
            },
            published,
        )
    }

    fn commit_edits<K: AsRef<[u8]>, R>(
        &self,
        run: impl FnOnce(&Index, Clock, &mut Option<R>) -> io::Result<Vec<(K, TransactionEdit)>>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        let mut pending = Some(run);
        let mut returned = None;
        // Put and Representation use the same WAL record. Publish the logical
        // edits below, after the entire frame has been installed.
        self.write_then(
            false,
            |index, clock| {
                let mut edits = pending.take().unwrap()(index, clock, &mut returned)?;
                for (key, edit) in &mut edits {
                    if let TransactionEdit::Patch { patch, .. } = edit {
                        let pos = index
                            .observed(key.as_ref(), clock.mono)
                            .ok_or(io::ErrorKind::InvalidInput)?;
                        let mut value = pos.load(&index.file)?;
                        patch.apply(&mut value)?;
                        *edit = TransactionEdit::Value(crate::Change::Put {
                            value,
                            expires_at: pos.deadline,
                        });
                    }
                }
                let mut ops = SmallVec::<[WalOp; 2]>::new();
                for (key, edit) in &edits {
                    let key = key.as_ref();
                    match edit {
                        TransactionEdit::Value(change) => {
                            if let Some(op) = operation(key, change, || Ok(clock.times()))? {
                                ops.push(op)
                            }
                        }
                        TransactionEdit::Representation { expires_at, .. }
                            if index
                                .observed(key, clock.mono)
                                .is_none_or(|pos| pos.deadline != *expires_at) =>
                        {
                            return Err(io::ErrorKind::InvalidInput.into());
                        }
                        TransactionEdit::Representation { value, expires_at }
                        | TransactionEdit::Put {
                            value,
                            expires_at,
                            no_evict: false,
                            ..
                        } => ops.push(put_operation(
                            key,
                            value,
                            *expires_at,
                            || Ok(clock.times()),
                        )?),
                        TransactionEdit::Expiration(at)
                        | TransactionEdit::Metadata {
                            expires_at: at,
                            no_evict: false,
                        } => {
                            let pos = index
                                .observed(key, clock.mono)
                                .ok_or(io::ErrorKind::InvalidInput)?;
                            ops.push(renewal(key, pos.len, *at, clock)?)
                        }
                        TransactionEdit::Touch => {}
                        _ => return Err(io::ErrorKind::Unsupported.into()),
                    }
                }
                let frame = encode(&ops)?;
                drop(ops);
                Ok((frame, edits))
            },
            |_index, _edits| {
                #[cfg(feature = "key-watch")]
                for (key, edit) in &_edits {
                    #[cfg(feature = "search")]
                    if crate::native::catalog::search_metadata(key.as_ref()) {
                        self.publish_search(key.as_ref(), edit);
                    }
                    let kind = match edit {
                        TransactionEdit::Value(crate::Change::Keep)
                        | TransactionEdit::Representation { .. } => continue,
                        TransactionEdit::Touch => crate::KeyPublication::Invalidate,
                        _ => crate::KeyPublication::Write,
                    };
                    _index.watches.get_mut().publish(key.as_ref(), kind);
                }
                published();
                _edits
            },
        )?;
        Ok(returned.unwrap())
    }
}
