//! Publication and snapshot primitives shared by volatile and journaled byte operations.
use super::{ByteStore, HashBytes, Table, table::Bucket};
use crate::{Change, DuplicateKey, EntryRef, OwnedBytes};
use parking_lot::RwLock;
use smallvec::SmallVec;
use std::{io, time::Instant};

pub(crate) enum RowChange<W> {
    Value(Change<W>),
    Touch,
    Expiration(Option<Instant>),
    Representation {
        value: W,
        expires_at: Option<Instant>,
    },
    // A logged DELETE on a miss remains a tombstone without invalidations.
    #[cfg(all(feature = "persistence", feature = "key-watch"))]
    MissingDelete,
}

impl<W> From<Change<W>> for RowChange<W> {
    #[inline]
    fn from(change: Change<W>) -> Self {
        Self::Value(change)
    }
}

impl From<crate::TransactionEdit> for RowChange<Vec<u8>> {
    fn from(edit: crate::TransactionEdit) -> Self {
        match edit {
            crate::TransactionEdit::Value(change) => Self::Value(change),
            crate::TransactionEdit::Touch => Self::Touch,
            crate::TransactionEdit::Expiration(at) => Self::Expiration(at),
            crate::TransactionEdit::Representation { value, expires_at } => {
                Self::Representation { value, expires_at }
            }
        }
    }
}

/// Cached route for repeated reads of the same immutable key.
#[derive(Copy, Clone)]
pub struct BytePreparedRead<'a> {
    table: &'a RwLock<Table>,
    key: &'a [u8],
    hash: u64,
}

impl BytePreparedRead<'_> {
    pub fn read<R>(&self, f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        f(self.table.read().read(self.hash, self.key))
    }
}

pub(super) type SnapshotRow<'a> = (&'a [u8], &'a [u8], Option<Instant>);

/// One binary row in an atomic replacement of the entire physical keyspace.
pub struct SnapshotEntry {
    pub key: Vec<u8>,
    pub value: Vec<u8>,
    pub expires_at: Option<Instant>,
}

impl ByteStore {
    /// Replace all physical keys at one publication boundary. The replacement
    /// is a cold import operation and locks all shards until publication finishes.
    #[cfg(any(feature = "persistence", feature = "search"))]
    pub fn replace_snapshot(&self, entries: Vec<SnapshotEntry>) -> io::Result<()> {
        self.replace_snapshot_after(entries, |_, _| Ok(()))
    }

    #[cfg(any(feature = "persistence", feature = "search"))]
    pub(crate) fn replace_snapshot_after(
        &self,
        mut entries: Vec<SnapshotEntry>,
        commit: impl FnOnce(&[Vec<u8>], &[SnapshotEntry]) -> io::Result<()>,
    ) -> io::Result<()> {
        entries.sort_unstable_by(|a, b| a.key.cmp(&b.key));
        if entries.windows(2).any(|w| w[0].key == w[1].key) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, DuplicateKey));
        }
        let mut tables: Vec<_> = self.shards.iter().map(|s| s.table.write()).collect();
        let mut obsolete = Vec::new();
        for table in &tables {
            table.visit_rows(|(key, _, _)| {
                if entries
                    .binary_search_by(|row| row.key.as_slice().cmp(key))
                    .is_err()
                {
                    obsolete.push(key.to_vec());
                }
                Ok(())
            })?;
        }
        commit(&obsolete, &entries)?;
        let mut retired = Vec::new();
        for key in obsolete {
            let route = self.write_route(&key);
            let table = &mut tables[route.1];
            let bucket = table.find(route.0, &key);
            if let Some(value) =
                self.apply_change::<Vec<u8>>(table, route, &key, bucket, Change::Delete.into())
            {
                retired.push(value);
            }
        }
        for row in entries {
            let route = self.write_route(&row.key);
            let table = &mut tables[route.1];
            let bucket = table.find(route.0, &row.key);
            if let Some(value) = self.apply_change(
                table,
                route,
                &row.key,
                bucket,
                Change::Put {
                    value: row.value,
                    expires_at: row.expires_at,
                }
                .into(),
            ) {
                retired.push(value);
            }
        }
        drop(tables);
        drop(retired);
        self.mark_native_expiry_rebuild();
        Ok(())
    }

    pub fn shard_count(&self) -> usize {
        self.shards.len()
    }

    pub fn resident_len(&self) -> usize {
        self.shards.iter().map(|s| s.table.read().len()).sum()
    }

    pub(crate) fn write_route(&self, key: &[u8]) -> (u64, usize) {
        let hash = self.hash.hash_bytes(key);
        (hash, self.shard_id(hash))
    }

    #[cfg(all(feature = "persistence", target_os = "linux"))]
    pub(crate) fn write_table(&self, id: usize) -> &RwLock<Table> {
        &self.shards[id].table
    }

    pub fn prepare_read<'a>(&'a self, key: &'a [u8]) -> BytePreparedRead<'a> {
        let (hash, id) = self.write_route(key);
        BytePreparedRead {
            table: &self.shards[id].table,
            key,
            hash,
        }
    }

    /// Declare distinct keys and atomically publish the callback's staged changes.
    /// All entries observe one time after every required shard has been locked.
    pub fn transaction<const N: usize, R>(
        &self,
        keys: [&[u8]; N],
        f: impl FnOnce([Option<EntryRef<'_, [u8]>>; N]) -> ([Change<Vec<u8>>; N], R),
    ) -> io::Result<R> {
        self.try_transaction(&keys, |entries| {
            let (changes, result) = f(std::array::from_fn(|i| entries[i]));
            Ok((changes, result))
        })
    }

    /// Atomically edit up to [crate::MAX_WRITE_KEYS] distinct keys, chosen at runtime.
    /// The callback must return one change per key, in caller order, and must not
    /// re-enter the store. Returning an error publishes no changes.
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
        self.try_transaction(keys, edit)
    }

    /// Atomically apply value and deadline edits under the same shard locks.
    /// A deadline edit must refer to a live original row.
    pub fn transaction_edits<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.try_transaction(keys, |entries| {
            let (edits, result) = edit(entries)?;
            crate::TransactionEdit::validate(&edits, entries)?;
            Ok((edits, result))
        })
    }

    /// Two routes need at most two guards; caller order and lock order may differ.
    fn try_pair<R, C, W: OwnedBytes, T: Into<RowChange<W>>>(
        &self,
        keys: [&[u8]; 2],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(C, R)>,
    ) -> io::Result<R>
    where
        C: AsRef<[T]> + IntoIterator<Item = T>,
    {
        let routes = keys.map(|key| self.write_route(key));
        if routes[0].0 == routes[1].0 && keys[0] == keys[1] {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, DuplicateKey));
        }
        let [a, b] = routes.map(|r| r.1);
        let low_id = a.min(b);
        let mut low = self.shards[low_id].table.write();
        let mut high = (a != b).then(|| self.shards[a.max(b)].table.write());
        let mut now = None;
        let rows = std::array::from_fn::<_, 2, _>(|i| {
            let (hash, shard) = routes[i];
            let table = if shard == low_id {
                &*low
            } else {
                high.as_deref().unwrap()
            };
            table.locate(hash, keys[i], || *now.get_or_insert_with(Instant::now))
        });
        let buckets = rows.map(|row| row.map(|(bucket, _)| bucket));
        let extents =
            rows.map(|row| row.and_then(|(_, e)| e.map(|e| (e.value.len(), e.expires_at))));
        let (changes, result) = edit(&rows.map(|row| row.and_then(|(_, entry)| entry)))?;
        if changes.as_ref().len() != 2 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "wrong transaction change count",
            ));
        }
        let mut retired = [None, None];
        let mut changed = false;
        for (i, change) in changes.into_iter().enumerate() {
            let change = change.into();
            if matches!(change, RowChange::Value(Change::Keep)) {
                continue;
            }
            let (hash, shard) = routes[i];
            let table = if shard == low_id {
                &mut *low
            } else {
                high.as_deref_mut().unwrap()
            };
            // Insertion, repacking or migration may invalidate the other bucket
            // only when both keys share a shard and the first was changed.
            let bucket = if a == b && changed {
                table.find(hash, keys[i])
            } else {
                buckets[i]
            };
            // An unchanged extent and deadline need no routing, reallocation or
            // sibling lookup. Owned buffers keep their usual transfer path.
            if !W::OWNS_BUFFER
                && let Some(bucket) = bucket
                && let RowChange::Value(Change::Put { value, expires_at }) = &change
                && extents[i] == Some((value.as_ref().len(), *expires_at))
            {
                table.touch(keys[i]);
                table.value_mut(bucket).copy_from_slice(value.as_ref());
                continue;
            }
            retired[i] = self.apply_change(table, routes[i], keys[i], bucket, change);
            changed = true;
        }
        drop(high);
        drop(low);
        drop(retired);
        Ok(result)
    }

    #[inline]
    pub(super) fn apply_change<W: OwnedBytes>(
        &self,
        table: &mut Table,
        (hash, shard): (u64, usize),
        key: &[u8],
        bucket: Option<Bucket>,
        change: RowChange<W>,
    ) -> Option<Vec<u8>> {
        #[cfg(feature = "search")]
        match &change {
            RowChange::Value(Change::Delete) => self.note_search_catalog(key, None),
            RowChange::Value(Change::Put { value, .. })
            | RowChange::Representation { value, .. } => {
                self.note_search_catalog(key, Some(value.as_ref()))
            }
            _ => {}
        }
        match change {
            RowChange::Touch => {
                table.touch(key);
                None
            }
            RowChange::Representation { value, expires_at } => {
                table.put_representation(&self.hash, hash, bucket, key, value.into(), expires_at)
            }
            RowChange::Expiration(at) => {
                table.touch(key);
                table.set_deadline(
                    bucket.expect("deadline change was staged for a locked live row"),
                    at,
                );
                self.note(&self.shards[shard], key, at);
                None
            }
            RowChange::Value(Change::Keep) => None,
            #[cfg(all(feature = "persistence", feature = "key-watch"))]
            RowChange::MissingDelete => bucket.and_then(|b| table.remove(b)),
            RowChange::Value(Change::Delete) => {
                table.touch(key);
                bucket.and_then(|b| table.remove(b))
            }
            RowChange::Value(Change::Put { value, expires_at }) => {
                let old = if W::OWNS_BUFFER {
                    table.put_owned(&self.hash, hash, bucket, key, value.into(), expires_at)
                } else {
                    table.put(&self.hash, hash, bucket, key, value.as_ref(), expires_at)
                };
                self.note(&self.shards[shard], key, expires_at);
                old
            }
        }
    }

    pub(crate) fn try_transaction<R, C, W: OwnedBytes, T: Into<RowChange<W>>>(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(C, R)>,
    ) -> io::Result<R>
    where
        C: AsRef<[T]> + IntoIterator<Item = T>,
    {
        if let [key] = keys {
            let route = self.write_route(key);
            let mut table = self.shards[route.1].table.write();
            let (bucket, entry) = table.locate(route.0, key, Instant::now).unzip();
            let (changes, out) = f(&[entry.flatten()])?;
            if changes.as_ref().len() != 1 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "wrong transaction change count",
                ));
            }
            let change = changes.into_iter().next().unwrap();
            let retired = self.apply_change(&mut table, route, key, bucket, change.into());
            drop(table);
            drop(retired);
            return Ok(out);
        }
        if let [a, b] = keys {
            return self.try_pair([a, b], f);
        }
        // Sort before acquiring guards. Equal hashes still require full byte equality.
        let routes: SmallVec<[_; 4]> = keys.iter().map(|key| self.write_route(key)).collect();
        let mut order: SmallVec<[_; 4]> = (0..keys.len()).collect();
        order.sort_unstable_by_key(|&i| (routes[i].1, routes[i].0, keys[i]));
        if order.windows(2).any(|p| keys[p[0]] == keys[p[1]]) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, DuplicateKey));
        }
        let mut locks: SmallVec<[_; 4]> =
            SmallVec::with_capacity(keys.len().min(self.shards.len()));
        let mut positions = SmallVec::<[usize; 4]>::from_elem(0, keys.len());
        for group in order.chunk_by(|&a, &b| routes[a].1 == routes[b].1) {
            let pos = locks.len();
            locks.push(self.shards[routes[group[0]].1].table.write());
            for &i in group {
                positions[i] = pos;
            }
        }
        let mut now = None;
        let entries: SmallVec<[_; 4]> = keys
            .iter()
            .enumerate()
            .map(|(i, key)| {
                locks[positions[i]]
                    .locate(routes[i].0, key, || *now.get_or_insert_with(Instant::now))
                    .and_then(|(_, e)| e)
            })
            .collect();
        let (changes, out) = f(&entries)?;
        drop(entries);
        if changes.as_ref().len() != keys.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "wrong transaction change count",
            ));
        }
        let mut retired: SmallVec<[_; 4]> = SmallVec::new();
        for (i, change) in changes.into_iter().enumerate() {
            let change = change.into();
            if matches!(change, RowChange::Value(Change::Keep)) {
                continue;
            }
            let hash = routes[i].0;
            let t = &mut locks[positions[i]];
            // A prior write to this shard can relocate rows, including across banks.
            let bucket = t.find(hash, keys[i]);
            if let Some(old) = self.apply_change(t, routes[i], keys[i], bucket, change) {
                retired.push(old);
            }
        }
        drop(locks);
        drop(retired);
        Ok(out)
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn shard_deadline_banks(&self, shard: usize) -> [bool; 2] {
        let shard = &self.shards[shard];
        [&shard.short_deadline, &shard.long_deadline]
            .map(|hint| hint.load(std::sync::atomic::Ordering::Relaxed) != super::NEVER)
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn with_locked_tables<R>(
        &self,
        f: impl FnOnce(&[parking_lot::RwLockUpgradableReadGuard<'_, Table>]) -> R,
    ) -> R {
        // Only one checkpoint can acquire the first upgradable guard. All
        // guards exclude writers while still permitting ordinary readers.
        let tables: Vec<_> = self
            .shards
            .iter()
            .map(|s| s.table.upgradable_read())
            .collect();
        f(&tables)
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn exchange_committed(
        &self,
        key: &[u8],
        change: Change<Vec<u8>>,
        commit: impl FnOnce(&Change<Vec<u8>>) -> io::Result<()>,
    ) -> io::Result<Option<Vec<u8>>> {
        let (h, shard) = self.write_route(key);
        let s = &self.shards[shard];
        let mut table = s.table.write();
        let located = table.locate(h, key, Instant::now);
        let live = located.is_some_and(|(_, e)| e.is_some());
        let pos = located.map(|(b, _)| b);
        commit(&change)?;
        let old = match change {
            Change::Keep => return Ok(None),
            Change::Delete => match pos {
                Some(b) if live => {
                    table.touch(key);
                    Some(table.take_live_at(b))
                }
                Some(b) => table.remove(b),
                None => None,
            },
            Change::Put { value, expires_at } => {
                let old = table.exchange_at(&self.hash, h, pos, key, value, expires_at);
                self.note(s, key, expires_at);
                old
            }
        };
        drop(table);
        Ok(if live { old } else { None })
    }

    #[cfg(all(feature = "persistence", target_os = "linux"))]
    pub(crate) fn publish_borrowed(
        &self,
        table: &mut Table,
        h: u64,
        key: &[u8],
        value: &[u8],
    ) -> Option<Vec<u8>> {
        table.upsert(&self.hash, h, key, value, None)
    }

    #[cfg(all(feature = "persistence", target_os = "linux"))]
    pub(crate) fn publish_put(
        &self,
        table: &mut Table,
        h: u64,
        key: &[u8],
        value: Vec<u8>,
        bucket: Option<super::table::Bucket>,
    ) -> Option<Vec<u8>> {
        table.exchange_at(&self.hash, h, bucket, key, value, None)
    }
}
