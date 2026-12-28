use super::{
    Bytes, Change, EntryRef, Instant, Operation, PersistentStore, Serialize, SystemTime, WalOp,
    can_shorten_deadline, detached_value, encode_put, encode_put_many, io, operation,
    set_put_frame_metadata,
};

impl<const SYNC: bool> PersistentStore<SYNC> {
    pub fn insert(&self, key: Vec<u8>, value: Vec<u8>) -> io::Result<Option<Vec<u8>>> {
        self.exchange(&key, Change::set(value))
    }
    pub fn insert_until(
        &self,
        key: Vec<u8>,
        value: Vec<u8>,
        at: Instant,
    ) -> io::Result<Option<Vec<u8>>> {
        self.exchange(&key, Change::until(value, at))
    }
    pub fn remove(&self, key: impl AsRef<[u8]>) -> io::Result<Option<Vec<u8>>> {
        self.exchange(key.as_ref(), Change::Delete)
    }
    /// Validate a live value under its shard guard, then journal the deletion
    /// and transfer ownership. Missing and expired keys return `Ok(None)`.
    /// A rejected or panicking validator leaves the live row and WAL untouched.
    /// The validator must not re-enter the store. I/O errors use the same
    /// commit and recovery semantics as other journaled mutations.
    pub fn try_take(
        &self,
        key: &[u8],
        validate: impl FnOnce(&[u8]) -> io::Result<()>,
    ) -> io::Result<Option<Vec<u8>>> {
        self.healthy()?;
        let mut pending = Some(validate);
        let old = self.inner.try_take(key, |value| {
            self.healthy()?;
            pending.take().unwrap()(value)?;
            self.append_change::<&[u8]>(key, &Change::Delete)
        })?;
        self.healthy()?;
        Ok(old)
    }
    fn exchange(&self, key: &[u8], change: Change<Vec<u8>>) -> io::Result<Option<Vec<u8>>> {
        self.healthy()?;
        let old = self
            .inner
            .exchange_committed(key, change, |change, no_evict| {
                self.append_change_with_metadata(key, change, no_evict)
            })?;
        self.healthy()?;
        Ok(detached_value(key.len(), old))
    }
    fn append_change<V: AsRef<[u8]>>(&self, key: &[u8], change: &Change<V>) -> io::Result<()> {
        self.append_change_with_metadata(key, change, false)
    }
    pub(super) fn append_change_with_metadata<V: AsRef<[u8]>>(
        &self,
        key: &[u8],
        change: &Change<V>,
        no_evict: bool,
    ) -> io::Result<()> {
        self.healthy()?;
        if let Some(op) = operation(key, change, || self.times())? {
            self.append(&[op.with_no_evict(no_evict)])?;
        }
        Ok(())
    }
    pub(super) fn update_operation<'a>(
        &self,
        key: &'a [u8],
        old: Option<EntryRef<'a, [u8]>>,
        change: &'a Change<Vec<u8>>,
        times: impl FnOnce() -> io::Result<(SystemTime, Instant)>,
    ) -> io::Result<Option<WalOp<'a>>> {
        let op = operation(key, change, times)?
            .map(|op| op.with_no_evict(old.is_some_and(|row| row.no_evict)));
        if let (Some(op), Change::Put { expires_at, .. }) = (&op, change)
            && let Some(delta) = self.set_delta(old, op, *expires_at)
        {
            return Ok(Some(delta));
        }
        if let (
            Some(row),
            Some(Operation::Put {
                key,
                value,
                expires_at,
                ..
            }),
            Change::Put {
                expires_at: new_at, ..
            },
        ) = (old, &op, change)
            && value.0.len() >= 1024
            && row.expires_at == *new_at
            && (new_at.is_none() || self.fixed_deadline_mapping())
            && let Some(prefix) = crate::native::stream_directory_offset(value.0)
            && prefix >= 512
            && crate::native::stream_directory_offset(row.value) == Some(prefix)
            && row.value[..prefix] == value.0[..prefix]
        {
            return Ok(Some(Operation::Suffix {
                key: Bytes(key.0),
                old_len: row.value.len(),
                prefix,
                bytes: Bytes(&value.0[prefix..]),
                expires_at: *expires_at,
            }));
        }
        Ok(op)
    }
    pub(crate) fn edit_field<const N: usize>(
        &self,
        key: &[u8],
        offset: usize,
        edit: impl FnOnce(&mut [u8; N]) -> io::Result<()>,
    ) -> io::Result<bool> {
        self.healthy()?;
        let mut pending = Some(edit);
        let updated = self.inner.edit_field(
            key,
            offset,
            |field| {
                self.healthy()?;
                pending.take().unwrap()(field)
            },
            |value, expires_at, no_evict| {
                let change = Change::Put { value, expires_at };
                if N >= value.len() || (expires_at.is_some() && !self.fixed_deadline_mapping()) {
                    return self.append_change_with_metadata(key, &change, no_evict);
                }
                let bytes = Bytes(&value[offset..][..N]);
                let op = match operation(key, &change, || self.times())?
                    .expect("a field edit changes a live value")
                {
                    Operation::Put {
                        key,
                        expires_at: Some(expires_at),
                        ..
                    } => Operation::TimedField {
                        key,
                        offset,
                        expires_at,
                        bytes,
                    },
                    Operation::Put { key, .. } => Operation::Field { key, offset, bytes },
                    op => op,
                };
                self.append(&[op])
            },
        )?;
        self.healthy()?;
        Ok(updated)
    }

    pub fn update<R>(
        &self,
        key: impl AsRef<[u8]>,
        update: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.update_observed(key, |entry, _| update(entry))
    }

    pub(crate) fn update_observed<R>(
        &self,
        key: impl AsRef<[u8]>,
        update: impl FnOnce(Option<EntryRef<'_, [u8]>>, bool) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        let key = key.as_ref();
        self.healthy()?;
        // Rejected callback results and unused captures may have arbitrary destructors.
        // Keep their ownership in this outer scope until the shard guard is gone.
        let mut pending = Some(update);
        let mut rejected = None;
        let result = self.inner.update_observed_encoded(key, |entry, expired| {
            if let Err(e) = self.healthy() {
                return (Change::Keep, Err(e));
            }
            let (change, result) = pending.take().unwrap()(entry, expired);
            let append = self
                .update_operation(key, entry, &change, || self.times())
                .and_then(|op| op.map_or(Ok(()), |op| self.append(&[op])));
            match append {
                Ok(()) => (change, Ok(result)),
                Err(e) => {
                    rejected = Some((change, result));
                    (Change::Keep, Err(e))
                }
            }
        })??;
        self.healthy()?;
        Ok(result)
    }
    /// Adaptive contention-free batch put: commits a prefix `entries[..m]` in one WAL frame.
    pub fn put_many_borrowed_prefix(&self, entries: &[(&[u8], &[u8])]) -> io::Result<usize> {
        self.healthy()?;
        if entries.is_empty() {
            return Ok(0);
        }
        #[cfg(not(feature = "search"))]
        if self.opaque_search_catalog() {
            return Ok(0);
        }
        let m = self
            .inner
            .put_many_borrowed_prefix(entries, |m, protected| {
                self.append_puts(&entries[..m], protected)
            })?;
        self.healthy()?;
        Ok(m)
    }

    fn append_puts(&self, entries: &[(&[u8], &[u8])], protected: &[bool]) -> io::Result<()> {
        self.healthy()?;
        let mut frame = encode_put_many(
            entries,
            protected,
            crate::commit::lanes::take_frame_buf(),
            crate::journal::FRAME_HEADER_LEN,
        )?;
        crate::journal::seal_frame(&mut frame);
        self.journal.append_framed(frame)
    }

    #[cfg(feature = "search")]
    pub(crate) fn replace_many_borrowed(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        self.healthy()?;
        if pairs.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::TooManyWriteKeys,
            ));
        }
        if pairs.is_empty() {
            return Ok(());
        }
        // Only sort references. Keep the last submitted value for each key.
        let mut entries = smallvec::SmallVec::<[_; 16]>::from_slice(pairs);
        entries.reverse();
        entries.sort_by_key(|&(k, _)| k);
        entries.dedup_by_key(|p| p.0);
        let result = self.inner.replace_many_committed(&entries, |protected| {
            crate::native::search::order::admit_unindexed(
                self.inner.search_cache(),
                entries.iter().map(|p| p.0),
            )?;
            self.append_puts(&entries, protected)
        });
        if result
            .as_ref()
            .is_err_and(crate::native::search::order::deferred)
        {
            return crate::native::search::order::replace_many(self, &entries);
        }
        result?;
        self.healthy()
    }

    pub fn put(&self, key: &[u8], value: &[u8], at: Option<Instant>) -> io::Result<()> {
        if at.is_some() {
            #[cfg(feature = "search")]
            return crate::native::search::order::borrowed_update(self, key, |_| {
                (
                    Change::Put {
                        value,
                        expires_at: at,
                    },
                    (),
                )
            });
            #[cfg(not(feature = "search"))]
            return self.update_borrowed(key, |_| {
                (
                    Change::Put {
                        value,
                        expires_at: at,
                    },
                    (),
                )
            });
        }
        self.put_permanent(
            key,
            value,
            #[cfg(not(feature = "search"))]
            false,
        )
    }

    pub(crate) fn put_permanent(
        &self,
        key: &[u8],
        value: &[u8],
        #[cfg(not(feature = "search"))] native: bool,
    ) -> io::Result<()> {
        // A blind permanent put's WAL bytes depend only on its input. Build the
        // exact frame and header outside the shard lock; append and publish under that lock.
        self.healthy()?;
        let mut frame = encode_put(
            key,
            value,
            crate::commit::lanes::take_frame_buf(),
            crate::journal::FRAME_HEADER_LEN,
        )?;
        crate::journal::seal_frame(&mut frame);
        #[cfg(not(feature = "search"))]
        let subexpiry = native && crate::native::has_subexpiry(value);
        #[cfg(target_os = "linux")]
        if SYNC && !self.put_lanes.is_empty() && !self.journal.capturing() {
            return self.original_put(
                key,
                value,
                frame,
                #[cfg(not(feature = "search"))]
                native,
                #[cfg(not(feature = "search"))]
                subexpiry,
            );
        }
        let direct = self.inner.update_borrowed(key, |entry| {
            #[cfg(feature = "search")]
            if self.search_cache().matches(key) {
                return (Change::Keep, Ok(false));
            }
            #[cfg(not(feature = "search"))]
            if native
                && self.opaque_search_catalog()
                && let Err(error) =
                    crate::native::catalog::put(true, key, entry.map(|row| row.value), value)
            {
                return (Change::Keep, Err(error));
            }
            #[cfg(not(feature = "search"))]
            if subexpiry {
                self.native_expiry_note(key);
            }
            if entry.is_some_and(|row| row.no_evict) {
                set_put_frame_metadata(&mut frame, true);
                crate::journal::seal_frame(&mut frame);
            }
            match self.journal.append_framed(frame) {
                Ok(()) => (Change::set(value), Ok(true)),
                Err(error) => (Change::Keep, Err(error)),
            }
        })??;
        #[cfg(feature = "search")]
        if !direct {
            return crate::native::search::order::borrowed_update(self, key, |_| {
                (Change::set(value), ())
            });
        }
        #[cfg(not(feature = "search"))]
        let _ = direct;
        self.healthy()
    }
    pub fn update_borrowed<'a, R>(
        &self,
        key: &[u8],
        update: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        self.update_observed_borrowed(key, |entry, _| update(entry))
    }

    pub(crate) fn update_observed_borrowed<'a, R>(
        &self,
        key: &[u8],
        update: impl FnOnce(Option<EntryRef<'_, [u8]>>, bool) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        self.healthy()?;
        // Rejected callback results and unused captures may have arbitrary destructors.
        // Keep their ownership in this outer scope until the shard guard is gone.
        let mut pending = Some(update);
        let mut rejected = None;
        let result = self
            .inner
            .update_observed_borrowed(key, |entry, expired| {
                if let Err(e) = self.healthy() {
                    return (Change::Keep, Err(e));
                }
                let (change, result) = pending.take().unwrap()(entry, expired);
                match self.append_change_with_metadata(
                    key,
                    &change,
                    entry.is_some_and(|row| row.no_evict),
                ) {
                    Ok(()) => (change, Ok(result)),
                    Err(e) => {
                        rejected = Some((change, result));
                        (Change::Keep, Err(e))
                    }
                }
            })??;
        self.healthy()?;
        Ok(result)
    }
    pub fn insert_if_absent(
        &self,
        key: impl AsRef<[u8]>,
        value: Vec<u8>,
        expires_at: Option<Instant>,
    ) -> io::Result<bool> {
        self.update(key, |entry| {
            if entry.is_none() {
                (Change::Put { value, expires_at }, None)
            } else {
                // The caller may offer a large allocation. Retire it after unlocking.
                (Change::Keep, Some(value))
            }
        })
        .map(|rejected| rejected.is_none())
    }
    pub fn set_expiration(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.set_expiration_if(key, at, |_| true)
    }
    pub fn set_expiration_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        self.inspect_and_set_expiration(key, at, |entry| {
            entry.is_some_and(|e| accept(e.expires_at))
        })
    }

    /// Inspect the borrowed value and choose whether to apply the new deadline.
    /// The callback runs once on a healthy store, including on a miss, under
    /// the key's guard. It must not re-enter the store. Its result and any
    /// externally prepared reply remain provisional until this call succeeds.
    pub fn inspect_and_set_expiration(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> bool,
    ) -> io::Result<bool> {
        self.healthy()?;
        let mut pending = Some(accept);
        // A rejected predicate leaves the resident entry untouched, even if its
        // deadline passes while the predicate is running.
        let attempt = self.inner.try_update_expiration(key, |entry| {
            self.healthy().map_err(Some)?;
            if !pending.take().unwrap()(entry) {
                return Err(None);
            }
            let Some(e) = entry else { return Err(None) };
            let change = Change::Put {
                value: e.value,
                expires_at: at,
            };
            let shorten = can_shorten_deadline(e.expires_at, at, self.fixed_deadline_mapping());
            let op = operation(key, &change, || self.times())
                .map_err(Some)?
                .expect("an expiration changes a live key")
                .with_no_evict(e.no_evict);
            self.append(&[op.deadline_only(!shorten)]).map_err(Some)?;
            Ok((at, ()))
        });
        self.healthy()?;
        match attempt {
            Ok(()) => Ok(true),
            Err(None) => Ok(false),
            Err(Some(error)) => Err(error),
        }
    }
    /// Observes the keys together and applies the callback's changes atomically.
    /// If a single key can settle a failed request, an application may check it
    /// with [Self::read] first. Recheck every success condition in the callback.
    /// See `cargo run --features persistence --example consume_once -- ./new-receipt-db`.
    pub fn replace_many_owned(&self, entries: Vec<(Vec<u8>, Vec<u8>)>) -> io::Result<()> {
        self.replace_many_owned_with_contract(
            entries,
            #[cfg(not(feature = "search"))]
            false,
        )
    }

    #[cfg(not(feature = "search"))]
    pub(crate) fn replace_native_many_owned(
        &self,
        entries: Vec<(Vec<u8>, Vec<u8>)>,
    ) -> io::Result<()> {
        self.replace_many_owned_with_contract(entries, true)
    }

    fn replace_many_owned_with_contract(
        &self,
        mut entries: Vec<(Vec<u8>, Vec<u8>)>,
        #[cfg(not(feature = "search"))] native: bool,
    ) -> io::Result<()> {
        self.healthy()?;
        if entries.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::TooManyWriteKeys,
            ));
        }
        if entries.is_empty() {
            return Ok(());
        }
        // Stable key order after reversal puts the last submitted value first.
        // This bounds long common-prefix comparisons even for a maximal batch.
        entries.reverse();
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        entries.dedup_by(|left, right| left.0 == right.0);
        let (keys, mut values): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        #[cfg(not(feature = "search"))]
        let subexpiry = if native {
            const { assert!(crate::MAX_WRITE_KEYS <= u64::BITS as usize) };
            values.iter().enumerate().fold(0u64, |mask, (i, value)| {
                mask | (u64::from(crate::native::has_subexpiry(value)) << i)
            })
        } else {
            0
        };
        let result = self
            .inner
            .replace_owned_after(&keys, &mut values, |values, rows| {
                self.healthy()?;
                #[cfg(not(feature = "search"))]
                if native && self.opaque_search_catalog() {
                    for ((key, value), row) in keys.iter().zip(values).zip(rows) {
                        crate::native::catalog::put(true, key, row.map(|row| row.value), value)?;
                    }
                }
                // Validate the whole batch before registering its final
                // native values, independently of search catalog presence.
                #[cfg(not(feature = "search"))]
                {
                    let mut pending = subexpiry;
                    while pending != 0 {
                        self.native_expiry_note(&keys[pending.trailing_zeros() as usize]);
                        pending &= pending - 1;
                    }
                }
                let pairs: smallvec::SmallVec<[_; 16]> = keys
                    .iter()
                    .zip(values)
                    .map(|(k, v)| (k.as_slice(), v.as_slice()))
                    .collect();
                let protected: smallvec::SmallVec<[_; 16]> = rows
                    .iter()
                    .map(|row| row.is_some_and(|e| e.no_evict))
                    .collect();
                self.append_puts(&pairs, &protected)
            });
        #[cfg(feature = "search")]
        if result
            .as_ref()
            .is_err_and(crate::native::search::order::deferred)
        {
            let pairs: Vec<_> = keys
                .iter()
                .zip(&values)
                .map(|(key, value)| (key.as_slice(), value.as_slice()))
                .collect();
            return crate::native::search::order::replace_many(self, &pairs);
        }
        result?;
        self.healthy()
    }
    pub fn remove_many_owned(&self, mut keys: Vec<Vec<u8>>) -> io::Result<usize> {
        self.dedup_delete_keys(&mut keys)?;
        let distinct: Vec<_> = keys.iter().map(Vec::as_slice).collect();
        self.remove_distinct(&distinct)
    }

    /// Delete a batch using the caller's key views as sorting scratch.
    /// Duplicate keys count once. All tombstones share one journal frame.
    pub fn remove_many_borrowed(&self, mut keys: Vec<&[u8]>) -> io::Result<usize> {
        self.dedup_delete_keys(&mut keys)?;
        self.remove_distinct(&keys)
    }

    fn dedup_delete_keys<K: Ord>(&self, keys: &mut Vec<K>) -> io::Result<()> {
        self.healthy()?;
        if keys.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::TooManyWriteKeys,
            ));
        }
        keys.sort_unstable();
        keys.dedup();
        Ok(())
    }

    fn remove_distinct(&self, distinct: &[&[u8]]) -> io::Result<usize> {
        if distinct.is_empty() {
            return Ok(0);
        }
        struct Deletes<'a>(&'a [&'a [u8]]);
        impl Serialize for Deletes<'_> {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_seq(self.0.iter().map(|key| WalOp::Delete { key: Bytes(key) }))
            }
        }
        let removed = self.inner.remove_keys_after(distinct, || {
            self.healthy()?;
            // Count live rows at admission even if a deadline passes during I/O.
            let at = Instant::now();
            self.append_operations(&Deletes(distinct))?;
            Ok(Some(at))
        });
        #[cfg(feature = "search")]
        if removed
            .as_ref()
            .is_err_and(crate::native::search::order::deferred)
        {
            return crate::native::search::order::remove_many(self, distinct);
        }
        let removed = removed?;
        self.healthy()?;
        Ok(removed)
    }
}
