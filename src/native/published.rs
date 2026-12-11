use super::NativeBackend;
#[cfg(not(feature = "search"))]
use crate::TooManyWriteKeys;
use crate::{Change, EntryRef, MAX_WRITE_KEYS, PublishFirstStore};
use std::{
    collections::BTreeMap,
    io,
    time::{Duration, Instant},
};

impl<const SYNC: bool> NativeBackend for PublishFirstStore<SYNC> {
    #[cfg(not(feature = "search"))]
    fn native_admission_cache(&self) -> Option<&super::admission::Cache> {
        Some(self.admission_cache())
    }
    #[cfg(not(feature = "search"))]
    fn native_admission_scope_with_publish<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.admission_transaction_scope_with_publish(run, published)
    }

    fn native_memory(&self) -> Option<&dyn crate::MemoryIntrospection> {
        Some(self)
    }
    fn native_bitmap_roaring(&self) -> bool {
        self.bitmap_roaring()
    }
    fn native_array_config(&self) -> super::ArrayConfig {
        self.array_config()
    }
    fn native_stream_config(&self) -> super::StreamConfig {
        self.stream_config()
    }
    fn native_transaction<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            super::admission::transaction(self, keys, edit)
        }
        #[cfg(feature = "search")]
        {
            #[cfg(feature = "search")]
            if keys.len() > MAX_WRITE_KEYS {
                return self.search_transaction_scope(|read| {
                    let entries: Vec<_> = keys.iter().map(|key| read.entry(key)).collect();
                    let (changes, result) = edit(&entries)?;
                    crate::TransactionEdit::validate(&changes, &entries)?;
                    let changes = keys
                        .iter()
                        .zip(changes)
                        .filter_map(|(key, change)| {
                            super::note_subexpiry_edit(self, key, &change);
                            (!matches!(change, crate::TransactionEdit::Value(Change::Keep)))
                                .then(|| (key.to_vec(), change))
                        })
                        .collect();
                    Ok((changes, result))
                });
            }
            self.ordered_batch(keys, |batch| {
                if keys.len() == 1 {
                    batch.reclaim_expired(0)?;
                }
                let entries: Vec<_> = (0..keys.len()).map(|i| batch.entry(i)).collect();
                let (changes, result) = edit(&entries)?;
                crate::TransactionEdit::validate(&changes, &entries)?;
                drop(entries);
                apply_edits(self, batch, keys, changes, 0)?;
                Ok(result)
            })
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_transaction<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        #[cfg(feature = "search")]
        if keys.len() > MAX_WRITE_KEYS {
            return self.search_transaction_scope(|read| {
                let entries: Vec<_> = keys.iter().map(|key| read.entry(key)).collect();
                let (changes, result) = edit(&entries)?;
                crate::TransactionEdit::validate(&changes, &entries)?;
                let changes = keys
                    .iter()
                    .zip(changes)
                    .filter_map(|(key, change)| {
                        super::note_subexpiry_edit(self, key, &change);
                        (!matches!(change, crate::TransactionEdit::Value(Change::Keep)))
                            .then(|| (key.to_vec(), change))
                    })
                    .collect();
                Ok((changes, result))
            });
        }
        self.ordered_batch(keys, |batch| {
            let entries: Vec<_> = (0..keys.len()).map(|i| batch.entry(i)).collect();
            let (changes, result) = edit(&entries)?;
            crate::TransactionEdit::validate(&changes, &entries)?;
            drop(entries);
            if keys.len() == 1 {
                batch.reclaim_expired(0)?;
            }
            apply_edits(self, batch, keys, changes, 0)?;
            Ok(result)
        })
    }
    fn native_transaction_lookup<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            &dyn Fn(usize) -> bool,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            super::admission::transaction_lookup(self, keys, edit)
        }
        #[cfg(feature = "search")]
        {
            let lazy_expiry = self.native_lazy_expiry_enabled();
            self.ordered_batch(keys, |batch| {
                let mut expired = 0u64;
                let entries: Vec<_> = (0..keys.len())
                    .map(|index| {
                        let (entry, due) = batch.observed_entry(index);
                        if due && lazy_expiry {
                            expired |= 1 << index;
                        }
                        entry
                    })
                    .collect();
                let (changes, result) = edit(&entries, &|index| {
                    1u64.checked_shl(index as u32)
                        .is_some_and(|mask| expired & mask != 0)
                })?;
                crate::TransactionEdit::validate(&changes, &entries)?;
                drop(entries);
                apply_edits(self, batch, keys, changes, expired)?;
                Ok(result)
            })
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_transaction_lookup<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            &dyn Fn(usize) -> bool,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        let lazy_expiry = self.native_lazy_expiry_enabled();
        self.ordered_batch(keys, |batch| {
            let mut expired = 0u64;
            let entries: Vec<_> = (0..keys.len())
                .map(|index| {
                    let (entry, due) = batch.observed_entry(index);
                    if due && lazy_expiry {
                        expired |= 1 << index;
                    }
                    entry
                })
                .collect();
            let (changes, result) = edit(&entries, &|index| {
                1u64.checked_shl(index as u32)
                    .is_some_and(|mask| expired & mask != 0)
            })?;
            crate::TransactionEdit::validate(&changes, &entries)?;
            drop(entries);
            apply_edits(self, batch, keys, changes, expired)?;
            Ok(result)
        })
    }
    #[cfg(feature = "search")]
    fn native_transaction_observed<R>(
        &self,
        keys: &[&[u8]],
        observed_index: usize,
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            bool,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        super::observed_position(keys, observed_index)?;
        if keys.len() > MAX_WRITE_KEYS {
            return super::observed_transaction_scope(self, keys, observed_index, edit);
        }
        self.ordered_batch(keys, |batch| {
            let (source, expired) = batch.observed_entry(observed_index);
            let entries: Vec<_> = (0..keys.len())
                .map(|i| {
                    if i == observed_index {
                        source
                    } else {
                        batch.entry(i)
                    }
                })
                .collect();
            let (changes, result) = edit(&entries, expired)?;
            crate::TransactionEdit::validate(&changes, &entries)?;
            drop(entries);
            let expired = if expired { 1u64 << observed_index } else { 0 };
            apply_edits(self, batch, keys, changes, expired)?;
            Ok(result)
        })
    }
    #[cfg(feature = "search")]
    fn native_search_cache(&self) -> Option<&super::search::order::Cache> {
        Some(self.search_cache())
    }
    #[cfg(feature = "search")]
    fn native_search_scope<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        self.search_transaction_scope(run)
    }
    fn native_note_subexpiry(&self, key: &[u8]) {
        self.native_expiry_note(key);
    }
    fn native_sweep_subexpiry(&self, budget: usize) -> io::Result<usize> {
        self.native_expiry_sweep(budget)
    }
    fn native_sweep_expired(&self, budget: usize) -> io::Result<()> {
        self.native_expiry_sweep_all(budget)
    }
    fn native_set_active_expiry(&self, enabled: bool) {
        self.native_expiry_enable(enabled);
    }
    fn native_active_expiry_enabled(&self) -> bool {
        self.native_expiry_enabled()
    }
    fn native_set_replica_mode(&self, replica: bool) {
        self.native_expiry_replica(replica);
    }
    #[cfg(feature = "key-watch")]
    fn native_observe_keys(&self, observer: &std::sync::Arc<crate::KeyObserver>) -> io::Result<()> {
        self.observe_keys(observer)
    }
    fn native_set_expiry_pause(&self, until: u64) {
        self.native_expiry_pause(until);
    }
    fn native_lazy_expiry_enabled(&self) -> bool {
        self.native_expiry_lazy_enabled()
    }
    fn native_expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<bool>,
    ) -> io::Result<bool> {
        #[cfg(not(feature = "search"))]
        if super::admission::metadata(key) {
            return super::admission::expire_metadata(self, key, at, accept);
        }
        self.ordered_batch(&[key], |batch| {
            batch.reclaim_expired(0)?;
            let entry = batch.entry(0);
            let accepted = accept(entry)? && entry.is_some();
            if accepted {
                batch.expire(0, at)?;
            }
            batch.finish_command()?;
            Ok(accepted)
        })
    }
    fn native_time_millis(&self) -> u64 {
        self.wall_time_millis()
    }
    fn native_entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.read_entry(key, read)
    }
    fn native_read<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.read(key, read)
    }
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.read_many_all(keys, read)
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.ttl(key)
    }
    fn native_byte_edit<R>(
        &self,
        key: &[u8],
        _intent: super::WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(crate::ByteEdit, R)>,
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            super::admission::byte_edit(self, key, _intent, prepare)
        }
        #[cfg(feature = "search")]
        {
            self.ordered_batch(&[key], |batch| {
                batch.reclaim_expired(0)?;
                let (edit, result) = prepare(batch.entry(0))?;
                batch.edit_bytes(0, edit)?;
                batch.finish_command()?;
                Ok(result)
            })
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_byte_edit<R>(
        &self,
        key: &[u8],
        _intent: super::WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(crate::ByteEdit, R)>,
    ) -> io::Result<R> {
        self.ordered_batch(&[key], |batch| {
            let (edit, result) = prepare(batch.entry(0))?;
            batch.reclaim_expired(0)?;
            batch.edit_bytes(0, edit)?;
            batch.finish_command()?;
            Ok(result)
        })
    }
    fn native_update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            super::admission::update(self, key, edit)
        }
        #[cfg(feature = "search")]
        {
            self.ordered_batch(&[key], |batch| {
                batch.reclaim_expired(0)?;
                let (change, result) = edit(batch.entry(0));
                if let Change::Put { value, .. } = &change
                    && super::has_subexpiry(value)
                {
                    self.native_note_subexpiry(key);
                }
                batch.set(0, change)?;
                batch.finish_command()?;
                Ok(result)
            })
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>, bool) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.ordered_batch(&[key], |batch| {
            let (entry, expired) = batch.observed_entry(0);
            let (change, result) = edit(entry, expired);
            batch.set(0, change)?;
            batch.finish_command()?;
            Ok(result)
        })
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        #[cfg(not(feature = "search"))]
        if super::admission::metadata(key) {
            return super::admission::expire_metadata(self, key, at, |row| {
                Ok(row.is_some_and(|row| at.is_some() || row.expires_at.is_some()))
            });
        }
        self.ordered_batch(&[key], |batch| {
            batch.reclaim_expired(0)?;
            let accepted = batch
                .entry(0)
                .is_some_and(|e| at.is_some() || e.expires_at.is_some());
            if accepted {
                batch.expire(0, at)?;
            }
            batch.finish_command()?;
            Ok(accepted)
        })
    }
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        if pairs.len() > MAX_WRITE_KEYS {
            #[cfg(feature = "search")]
            return super::search::order::replace_many(self, pairs);
            #[cfg(not(feature = "search"))]
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                TooManyWriteKeys,
            ));
        }
        let final_values: BTreeMap<_, _> = pairs.iter().copied().collect();
        let keys: Vec<_> = final_values.keys().copied().collect();
        let direct = self.ordered_batch(&keys, |batch| {
            #[cfg(feature = "search")]
            if self.search_cache().generation() != 0
                && keys.iter().any(|key| self.search_cache().matches(key))
            {
                return Ok(false);
            }
            #[cfg(not(feature = "search"))]
            {
                let Some(admission) = self.admission_cache().admission() else {
                    return Ok(false);
                };
                for (i, (key, value)) in final_values.iter().enumerate() {
                    admission.put(key, batch.entry(i).map(|row| row.value), value)?;
                }
            }
            for (i, value) in final_values.values().enumerate() {
                #[cfg(not(feature = "search"))]
                if super::has_subexpiry(value) {
                    self.native_note_subexpiry(keys[i]);
                }
                batch.set(i, Change::set(value.to_vec()))?;
            }
            batch.finish_command().map(|()| true)
        })?;
        #[cfg(feature = "search")]
        if !direct {
            return super::search::order::replace_many(self, pairs);
        }
        #[cfg(not(feature = "search"))]
        if !direct {
            return super::admission::replace_many(self, pairs);
        }
        Ok(())
    }
}

fn apply_edits(
    backend: &impl NativeBackend,
    batch: &mut crate::OrderedBatch<'_>,
    keys: &[&[u8]],
    changes: Vec<crate::TransactionEdit>,
    expired: u64,
) -> io::Result<()> {
    for (i, change) in changes.into_iter().enumerate() {
        super::note_subexpiry_edit(backend, keys[i], &change);
        match change {
            crate::TransactionEdit::Touch => batch.touch(i)?,
            crate::TransactionEdit::Patch { patch, access } => {
                batch.edit_bytes(i, crate::ByteEdit::Patch(patch))?;
                if !matches!(access, crate::AccessMetadata::Preserve) {
                    batch.set_access(i, access)?;
                }
            }
            crate::TransactionEdit::Put {
                value,
                expires_at,
                no_evict,
                access,
            } => {
                batch.put_object(i, value, expires_at, no_evict)?;
                if !matches!(access, crate::AccessMetadata::Preserve) {
                    batch.set_access(i, access)?;
                }
            }
            crate::TransactionEdit::Metadata {
                expires_at,
                no_evict,
            } => batch.metadata(i, expires_at, no_evict)?,
            crate::TransactionEdit::Value(change) => {
                let reclaimed = expired & (1 << i) != 0 && matches!(change, Change::Delete);
                batch.set(i, change)?;
                if reclaimed {
                    // Filtered expired rows still have a physical predecessor.
                    batch.touch(i)?;
                }
            }
            crate::TransactionEdit::Expiration(at) => batch.expire(i, at)?,
            crate::TransactionEdit::Representation { value, expires_at } => {
                batch.representation(i, value, expires_at)?;
            }
        }
    }
    batch.finish_command()
}
