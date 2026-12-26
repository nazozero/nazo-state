use super::{Change, EntryRef, PersistentStore, io, operation};

type DurableEditsFn<'a> =
    dyn FnMut(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<Vec<crate::TransactionEdit>> + 'a;
type DurableObservedEditsFn<'a> =
    dyn FnMut(&[Option<EntryRef<'_, [u8]>>], u64) -> io::Result<Vec<crate::TransactionEdit>> + 'a;
type DurableScopeFn<'a> = dyn FnMut(&dyn crate::TransactionRead) -> io::Result<Vec<(Vec<u8>, crate::TransactionEdit)>>
    + 'a;

impl<const SYNC: bool> PersistentStore<SYNC> {
    pub fn transaction<const N: usize, R>(
        &self,
        keys: [impl AsRef<[u8]>; N],
        update: impl FnOnce([Option<EntryRef<'_, [u8]>>; N]) -> ([Change<Vec<u8>>; N], R),
    ) -> io::Result<R> {
        self.transaction_encoded(keys.each_ref().map(AsRef::as_ref), update)
    }

    pub(crate) fn transaction_encoded<const N: usize, R, W: crate::OwnedBytes>(
        &self,
        keys: [&[u8]; N],
        update: impl FnOnce([Option<EntryRef<'_, [u8]>>; N]) -> ([Change<W>; N], R),
    ) -> io::Result<R> {
        self.commit_transaction(&keys, |entries| {
            Ok(update(std::array::from_fn(|i| entries[i])))
        })
    }

    /// Atomically edit up to [crate::MAX_WRITE_KEYS] distinct keys chosen at runtime.
    /// The callback returns one change in caller order for every key, and must not
    /// re-enter the store. A callback or cardinality error publishes nothing and
    /// appends no WAL record. Successful edits are recorded as one transaction,
    /// not as the separately recoverable commands of [Self::ordered_batch].
    pub fn transaction_dyn<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<Change<Vec<u8>>>, R)>,
    ) -> io::Result<R> {
        if keys.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::TooManyWriteKeys,
            ));
        }
        self.commit_transaction(keys, edit)
    }

    pub fn transaction_edits<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.transaction_edits_with_publish(keys, edit, || {})
    }

    /// Publish an infallible notification after the selected WAL write/sync
    /// barrier and all row edits, before releasing the affected shard guards.
    /// No-op transactions invoke it too; rejected edits and WAL failures do not.
    /// The hook must not panic, re-enter the store, or wait for its locks.
    pub fn transaction_edits_with_publish<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        let mut out = None;
        let mut edit = Some(edit);
        let mut published = Some(published);
        let mut adapt = |entries: &[Option<EntryRef<'_, [u8]>>]| {
            let (edits, value) = edit.take().unwrap()(entries)?;
            out = Some(value);
            Ok(edits)
        };
        let mut publish = || published.take().unwrap()();
        self.transaction_edits_with_publish_inner(keys, &mut adapt, &mut publish)?;
        Ok(out.unwrap())
    }

    #[inline(never)]
    fn transaction_edits_with_publish_inner(
        &self,
        keys: &[&[u8]],
        edit: &mut DurableEditsFn<'_>,
        published: &mut dyn FnMut(),
    ) -> io::Result<()> {
        self.healthy()?;
        let mut wal_committed = false;
        let res = self.inner.try_transaction_with_publish(
            keys,
            |entries| {
                self.healthy()?;
                let edits = edit(entries)?;
                crate::TransactionEdit::validate(&edits, entries).and_then(|()| {
                    self.append_transaction_edits(
                        keys.iter()
                            .copied()
                            .zip(entries.iter().copied())
                            .zip(edits.iter()),
                    )
                })?;
                wal_committed = true;
                Ok((edits, ()))
            },
            published,
        );
        if let Err(err) = res {
            if wal_committed {
                self.journal.fence();
            }
            return Err(err);
        }
        self.healthy()?;
        Ok(())
    }

    /// Same WAL-before-publication contract, with physical-expiry observations
    /// supplied under the same guards as the logical entries.
    pub fn transaction_observed_with_publish<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            u64,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        let mut edit = Some(edit);
        let mut published = Some(published);
        let mut out = None;
        let mut adapt = |entries: &[Option<EntryRef<'_, [u8]>>], expired| {
            let (edits, value) = edit.take().unwrap()(entries, expired)?;
            out = Some(value);
            Ok(edits)
        };
        let mut publish = || published.take().unwrap()();
        self.transaction_observed_with_publish_inner(keys, &mut adapt, &mut publish)?;
        Ok(out.unwrap())
    }

    #[inline(never)]
    fn transaction_observed_with_publish_inner(
        &self,
        keys: &[&[u8]],
        edit: &mut DurableObservedEditsFn<'_>,
        published: &mut dyn FnMut(),
    ) -> io::Result<()> {
        if keys.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::TooManyWriteKeys,
            ));
        }
        self.healthy()?;
        let mut wal_committed = false;
        let res = self.inner.try_transaction_observed_with_publish(
            keys,
            |entries, expired| {
                self.healthy()?;
                let edits = edit(entries, expired)?;
                crate::TransactionEdit::validate(&edits, entries).and_then(|()| {
                    self.append_transaction_edits(
                        keys.iter()
                            .copied()
                            .zip(entries.iter().copied())
                            .zip(edits.iter()),
                    )
                })?;
                wal_committed = true;
                Ok((edits, ()))
            },
            published,
        );
        if let Err(err) = res {
            if wal_committed {
                self.journal.fence();
            }
            return Err(err);
        }
        self.healthy()?;
        Ok(())
    }

    /// Atomically discover keys, borrow rows and commit all resulting edits.
    /// The complete operation holds every shard guard. Sync mode persists one
    /// complete WAL frame before any edited row becomes visible.
    pub fn transaction_scope<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        self.transaction_scope_with_publish(run, || {})
    }

    /// Discover and edit keys atomically, then notify after successful WAL
    /// write/sync and publication while every shard is still locked. The hook
    /// also runs for zero edits, and must not panic or re-enter the store.
    pub fn transaction_scope_with_publish<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.transaction_scope_mode_with_publish(false, run, published)
    }

    /// Replay authoritative effects against physical rows, including locally
    /// expired predecessors. The WAL still commits before any publication.
    pub fn transaction_replay_scope_with_publish<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.transaction_scope_mode_with_publish(true, run, published)
    }

    fn transaction_scope_mode_with_publish<R>(
        &self,
        physical: bool,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        let mut run = Some(run);
        let mut published = Some(published);
        let mut out = None;
        let mut adapt = |read: &dyn crate::TransactionRead| {
            let (edits, value) = run.take().unwrap()(read)?;
            out = Some(value);
            Ok(edits)
        };
        let mut publish = || published.take().unwrap()();
        self.transaction_scope_mode_inner(physical, &mut adapt, &mut publish)?;
        Ok(out.unwrap())
    }

    #[inline(never)]
    fn transaction_scope_mode_inner(
        &self,
        physical: bool,
        run: &mut DurableScopeFn<'_>,
        published: &mut dyn FnMut(),
    ) -> io::Result<()> {
        self.healthy()?;
        let mut wal_committed = false;
        let res = self.inner.transaction_scope_mode_after(
            physical,
            |read| {
                self.healthy()?;
                Ok((run(read)?, ()))
            },
            |read, edits| {
                self.append_transaction_edits(edits.iter().map(|(key, edit)| {
                    ((key.as_slice(), edit.scope_predecessor(read, key)), edit)
                }))?;
                wal_committed = true;
                Ok(())
            },
            published,
        );
        if let Err(err) = res {
            if wal_committed {
                self.journal.fence();
            }
            return Err(err);
        }
        self.healthy()?;
        Ok(())
    }

    fn commit_transaction<R, C, W: crate::OwnedBytes>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(C, R)>,
    ) -> io::Result<R>
    where
        C: AsRef<[Change<W>]> + IntoIterator<Item = Change<W>>,
    {
        self.healthy()?;
        let mut rejected = None;
        let result = self.inner.try_transaction(keys, |entries| {
            self.healthy()?;
            let (changes, result) = edit(entries)?;
            // Check before appending, not at the table publication boundary:
            // zip would otherwise persist a prefix of a malformed change set.
            let write = if changes.as_ref().len() == keys.len() {
                self.append_changes(keys, changes.as_ref(), entries)
            } else {
                Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "wrong transaction change count",
                ))
            };
            if let Err(error) = write {
                // Drop user-owned results after the shard guards are released.
                rejected = Some((changes, result));
                return Err(error);
            }
            Ok((changes, result))
        })?;
        self.healthy()?;
        Ok(result)
    }

    fn append_changes<W: AsRef<[u8]>>(
        &self,
        keys: &[&[u8]],
        changes: &[Change<W>],
        entries: &[Option<EntryRef<'_, [u8]>>],
    ) -> io::Result<()> {
        self.healthy()?;
        if changes.iter().all(|op| matches!(op, Change::Keep)) {
            return Ok(());
        }
        let mut sample = None;
        let mut times = || match sample {
            Some(pair) => Ok(pair),
            None => Ok(*sample.insert(self.times()?)),
        };
        let operations = keys
            .iter()
            .zip(changes)
            .zip(entries)
            .filter_map(|((k, c), row)| {
                operation(k, c, &mut times)
                    .map(|op| op.map(|op| op.with_no_evict(row.is_some_and(|row| row.no_evict))))
                    .transpose()
            })
            .collect::<io::Result<Vec<_>>>()?;
        self.append(&operations)
    }
}
