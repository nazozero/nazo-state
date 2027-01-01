//! Publication and snapshot primitives shared by volatile and journaled byte operations.
use super::{ByteStore, HashBytes, Table, clock, table::Bucket};
use crate::time::Instant;
use crate::{Change, DuplicateKey, EntryRef, OwnedBytes};
use smallvec::SmallVec;
use std::io;

type TransactionCallback<'a, C> =
    dyn FnMut(&[Option<EntryRef<'_, [u8]>>], u64) -> io::Result<(C, ())> + 'a;

pub(crate) enum RowChange<W> {
    ContainerDelta(Box<crate::native::ContainerDelta>),
    Value(Change<W>),
    Patch {
        patch: crate::BytePatch,
        access: crate::AccessMetadata,
    },
    Put {
        value: W,
        expires_at: Option<Instant>,
        no_evict: bool,
        access: crate::AccessMetadata,
    },
    Metadata {
        expires_at: Option<Instant>,
        no_evict: bool,
    },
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

#[cfg(test)]
#[path = "../../tests/unit/byte_memory/transaction/publication_tests.rs"]
mod publication_tests;

impl<W> RowChange<W> {
    pub(super) fn inherit(self, no_evict: bool) -> Self {
        match self {
            Self::Value(Change::Put { value, expires_at }) if no_evict => Self::Put {
                value,
                expires_at,
                no_evict,
                access: Default::default(),
            },
            other => other,
        }
    }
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
            crate::TransactionEdit::ContainerDelta(d) => Self::ContainerDelta(d),
            crate::TransactionEdit::Access(_) => Self::Value(crate::Change::Keep),
            crate::TransactionEdit::Value(change) => Self::Value(change),
            crate::TransactionEdit::Patch { patch, access } => Self::Patch { patch, access },
            crate::TransactionEdit::Put {
                value,
                expires_at,
                no_evict,
                access,
            } => Self::Put {
                value,
                expires_at,
                no_evict,
                access,
            },
            crate::TransactionEdit::Metadata {
                expires_at,
                no_evict,
            } => Self::Metadata {
                expires_at,
                no_evict,
            },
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
    store: &'a ByteStore,
    key: &'a [u8],
    hash: u64,
}

impl BytePreparedRead<'_> {
    pub fn read<R>(&self, f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        self.store.read_routed(self.hash, self.key, f)
    }
}

pub(super) type SnapshotRow<'a> = (&'a [u8], &'a [u8], Option<Instant>, bool);

/// One binary row in an atomic replacement of the entire physical keyspace.
pub struct SnapshotEntry {
    pub no_evict: bool,
    pub key: Vec<u8>,
    pub value: Vec<u8>,
    pub expires_at: Option<Instant>,
}

impl ByteStore {
    /// Replace all physical keys at one publication boundary. The replacement
    /// is a cold import operation and locks all shards until publication finishes.
    #[cfg(any(feature = "persistence", feature = "search"))]
    pub fn replace_snapshot(&self, entries: Vec<SnapshotEntry>) -> io::Result<()> {
        self.replace_snapshot_with_publish(entries, || {})
    }

    /// Replace the keyspace and run an infallible notification after all rows
    /// are visible but before any shard guard is released. The notification
    /// must not panic, re-enter the store or wait for another storage operation.
    #[cfg(any(feature = "persistence", feature = "search"))]
    pub fn replace_snapshot_with_publish(
        &self,
        entries: Vec<SnapshotEntry>,
        published: impl FnOnce(),
    ) -> io::Result<()> {
        self.replace_snapshot_after(entries, |_, _| Ok(()), published)
    }

    #[cfg(any(feature = "persistence", feature = "search"))]
    pub(crate) fn replace_snapshot_after(
        &self,
        mut entries: Vec<SnapshotEntry>,
        commit: impl FnOnce(&[Vec<u8>], &[SnapshotEntry]) -> io::Result<()>,
        published: impl FnOnce(),
    ) -> io::Result<()> {
        entries.sort_unstable_by(|a, b| a.key.cmp(&b.key));
        if entries.windows(2).any(|w| w[0].key == w[1].key) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, DuplicateKey));
        }
        let mut tables: Vec<_> = self.shards.iter().map(|s| s.table.write()).collect();
        let mut obsolete = Vec::new();
        for table in &tables {
            table.visit_payloads(|key, _, _, _| {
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
                self.apply_change::<Vec<u8>>(table, route, &key, bucket, Change::Delete.into())?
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
                RowChange::Put {
                    value: row.value,
                    expires_at: row.expires_at,
                    no_evict: row.no_evict,
                    access: Default::default(),
                },
            )? {
                retired.push(value);
            }
        }
        published();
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

    // Callers sort by shard first and retain each guard through the snapshot.
    // WATCH permits duplicate keys, while transactions reject them before locking.
    pub(super) fn lock_write_routes<'a>(
        &'a self,
        routes: &[(u64, usize)],
        order: &[usize],
        positions: &mut [usize],
        mut retain: impl FnMut(super::TableWrite<'a>),
    ) {
        let groups = order.chunk_by(|&a, &b| routes[a].1 == routes[b].1);
        for (slot, group) in groups.enumerate() {
            retain(self.shards[routes[group[0]].1].table.write());
            for &i in group {
                positions[i] = slot;
            }
        }
    }

    /// Adaptive contention-free multi-put: locks shard 0 blocking, then greedily acquires
    /// additional shards for `entries[1..]` via non-blocking `try_write()`. Stops immediately
    /// on the first contended shard (zero deadlock risk, zero shard-lock convoying).
    /// Calls `commit(m, &protected)` under all held guards and publishes `entries[..m]`
    /// in exact sequential order, retiring old payloads after dropping all guards.
    #[cfg(feature = "persistence")]
    pub(crate) fn put_many_borrowed_prefix(
        &self,
        entries: &[(&[u8], &[u8])],
        commit: impl FnOnce(usize, &[bool]) -> io::Result<()>,
    ) -> io::Result<usize> {
        let n = entries.len();
        if n == 0 {
            return Ok(0);
        }
        let (h0, s0) = self.write_route(entries[0].0);
        let mut guards: SmallVec<[(usize, super::TableWrite<'_>); 16]> = SmallVec::new();
        let mut routes: SmallVec<[(u64, usize); 16]> = SmallVec::new();
        guards.push((s0, self.shards[s0].table.write()));
        // Catalog installation locks all shards. Sample only after acquiring
        // the first guard, which pins this generation through publication.
        #[cfg(feature = "search")]
        let check_search = self.search.generation() != 0;
        #[cfg(feature = "search")]
        if check_search && self.search.matches(entries[0].0) {
            return Ok(0);
        }
        routes.push((h0, 0));
        for &(key, _) in &entries[1..] {
            let (hash, sid) = self.write_route(key);
            let (gidx, acquired) = if let Some(gidx) = guards.iter().position(|g| g.0 == sid) {
                (gidx, None)
            } else if let Some(guard) = self.shards[sid].table.try_write() {
                (guards.len(), Some(guard))
            } else {
                break;
            };
            // A rename can move a binding without changing the catalog.
            // Inspect it only while holding this key's shard.
            #[cfg(feature = "search")]
            if check_search && self.search.matches(key) {
                break;
            }
            if let Some(guard) = acquired {
                guards.push((sid, guard));
            }
            routes.push((hash, gidx));
        }
        let m = routes.len();
        let now = Instant::now();
        let mut protected: SmallVec<[bool; 16]> = SmallVec::with_capacity(m);
        for (&(key, _), &(hash, gidx)) in entries[..m].iter().zip(&routes) {
            protected.push(guards[gidx].1.protected_at(hash, key, now));
        }
        commit(m, &protected)?;
        let mut retired: SmallVec<[_; 16]> = SmallVec::new();
        for ((&(key, value), &(hash, gidx)), &prot) in
            entries[..m].iter().zip(&routes).zip(&protected)
        {
            let table = &mut guards[gidx].1;
            if let Some(old) = self.publish_borrowed(table, hash, key, value) {
                retired.push(old);
            }
            if prot {
                table.overwrite_metadata(hash, key, true);
            }
        }
        drop(guards);
        drop(retired);
        Ok(m)
    }

    #[cfg(all(feature = "persistence", target_os = "linux"))]
    pub(crate) fn write_table(&self, id: usize) -> &super::TableLock {
        &self.shards[id].table
    }

    pub fn prepare_read<'a>(&'a self, key: &'a [u8]) -> BytePreparedRead<'a> {
        let hash = self.hash.hash_bytes(key);
        BytePreparedRead {
            store: self,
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
        crate::TooManyWriteKeys::check(keys.len())?;
        self.try_transaction(keys, edit)
    }

    /// Atomically apply value and deadline edits under the same shard locks.
    /// A deadline edit must refer to a live original row.
    pub fn transaction_edits<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.transaction_edits_with_publish(keys, edit, || {})
    }

    /// Invoke `published` after all edits while the affected shard guards are
    /// still held. Successful all-Keep and empty-key transactions invoke it
    /// once too. It must not panic, re-enter the store, or wait for its locks.
    pub fn transaction_edits_with_publish<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.commit_edits(keys, |entries, _| edit(entries), published)
    }

    /// Observe which declared keys have a physical row whose deadline has passed.
    /// Bit i refers to keys[i]; live entries retain the ordinary API semantics.
    /// Observing does not delete a row or notify observers. The callback chooses
    /// when to return a Delete, subject to the same atomic publication boundary.
    pub fn transaction_observed_with_publish<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            u64,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        crate::TooManyWriteKeys::check(keys.len())?;
        self.commit_edits(keys, edit, published)
    }

    fn commit_edits<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            u64,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        // Drop a rejected callback result only after releasing the shard guards.
        let mut rejected = None;
        self.try_transaction_observed_with_publish(
            keys,
            |entries, expired| {
                let (edits, result) = edit(entries, expired)?;
                if let Err(error) = crate::TransactionEdit::validate(&edits, entries) {
                    rejected = Some(result);
                    return Err(error);
                }
                Ok((edits, result))
            },
            published,
        )
    }

    /// Two routes need at most two guards; caller order and lock order may differ.
    #[inline]
    fn try_pair<R, C, W: OwnedBytes, T: Into<RowChange<W>>>(
        &self,
        keys: [&[u8]; 2],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>], u64) -> io::Result<(C, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R>
    where
        C: AsRef<[T]> + IntoIterator<Item = T>,
    {
        let mut pending = None;
        let routes = keys.map(|key| self.write_route(key));
        if routes[0].0 == routes[1].0 && keys[0] == keys[1] {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, DuplicateKey));
        }
        let [a, b] = routes.map(|r| r.1);
        let low_id = a.min(b);
        let mut low = self.shards[low_id].table.write();
        let mut high = (a != b).then(|| self.shards[a.max(b)].table.write());
        let mut now = None;
        let (left, right) = match &high {
            None => (&*low, &*low),
            Some(other) if a == low_id => (&*low, &**other),
            Some(other) => (&**other, &*low),
        };
        let rows = [
            left.locate(routes[0].0, keys[0], clock::cached(&mut now)),
            right.locate(routes[1].0, keys[1], clock::cached(&mut now)),
        ];
        let buckets = rows.map(|row| row.map(|(bucket, _)| bucket));
        // Only a live predecessor can supply an extent or eviction protection.
        let extents = rows
            .map(|row| row.and_then(|(_, e)| e.map(|e| (e.value.len(), e.expires_at, e.no_evict))));
        let expired = rows.iter().enumerate().fold(0, |bits, (i, row)| {
            bits | if row.is_some_and(|(_, entry)| entry.is_none()) {
                1 << i
            } else {
                0
            }
        });
        let (changes, result) = edit(&rows.map(|row| row.and_then(|(_, entry)| entry)), expired)?;
        let _ = pending.insert(result);
        if changes.as_ref().len() != 2 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "wrong transaction change count",
            ));
        }
        let mut retired = [None, None];
        let mut changed = false;
        let mut changes = changes.into_iter();
        for i in 0..2 {
            let change = changes.next().expect("validated pair").into();
            if matches!(change, RowChange::Value(Change::Keep)) {
                continue;
            }
            let (hash, shard) = routes[i];
            let table = if shard == low_id {
                &mut low
            } else {
                high.as_mut().unwrap()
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
                && extents[i] == Some((value.as_ref().len(), *expires_at, false))
                && !table.is_container(bucket)
            {
                table.replace_fixed(bucket, keys[i], value.as_ref());
                self.note_search_catalog(keys[i], Some(value.as_ref()));
                continue;
            }
            retired[i] = self.apply_change(
                table,
                routes[i],
                keys[i],
                bucket,
                change.inherit(extents[i].is_some_and(|(_, _, keep)| keep)),
            )?;
            changed = true;
        }
        published();
        drop(high);
        drop(low);
        drop(retired);
        Ok(pending.take().unwrap())
    }

    #[inline(never)]
    pub(super) fn apply_change<W: OwnedBytes>(
        &self,
        table: &mut Table,
        (hash, shard): (u64, usize),
        key: &[u8],
        bucket: Option<Bucket>,
        change: RowChange<W>,
    ) -> io::Result<Option<super::table::RetiredPayload>> {
        match &change {
            RowChange::Value(Change::Delete) => self.note_search_catalog(key, None),
            RowChange::Value(Change::Put { value, .. })
            | RowChange::Put { value, .. }
            | RowChange::Representation { value, .. } => {
                self.note_search_catalog(key, Some(value.as_ref()))
            }
            _ => {}
        }
        let put = |table: &mut Table, value: W, expires_at| {
            if W::OWNS_BUFFER {
                table.put_owned(&self.hash, hash, bucket, key, value.into(), expires_at)
            } else {
                table.put(&self.hash, hash, bucket, key, value.as_ref(), expires_at)
            }
        };
        match change {
            RowChange::ContainerDelta(d) => {
                self.apply_container(table, (hash, shard), key, bucket, &d)
            }
            RowChange::Patch { patch, access } => {
                let bucket = bucket.expect("validated live patch predecessor");
                let retired = self.apply_patch(table, key, bucket, &patch);
                if let Some(word) = access.word() {
                    table.set_access_word(bucket, word);
                }
                Ok(retired)
            }
            RowChange::Metadata {
                expires_at,
                no_evict,
            } => {
                let bucket = bucket.expect("metadata edit has a live predecessor");
                table.touch(key);
                if table.bucket_deadline(bucket) != expires_at {
                    table.set_deadline(bucket, expires_at);
                    self.note(&self.shards[shard], key, expires_at);
                }
                table.set_no_evict(bucket, no_evict);
                Ok(None)
            }
            RowChange::Put {
                value,
                expires_at,
                no_evict,
                access,
            } => {
                let old = put(table, value, expires_at);
                let destination = table.find(hash, key).unwrap();
                table.set_no_evict(destination, no_evict);
                if let Some(word) = access.word() {
                    table.set_access_word(destination, word);
                }
                self.note(&self.shards[shard], key, expires_at);
                Ok(old)
            }
            RowChange::Touch => {
                table.invalidate(key);
                Ok(None)
            }
            RowChange::Representation { value, expires_at } => Ok(table.put_representation(
                &self.hash,
                hash,
                bucket,
                key,
                value.into(),
                expires_at,
            )),
            RowChange::Expiration(at) => {
                let bucket = bucket.expect("deadline change was staged for a locked live row");
                if table.bucket_deadline(bucket) != at {
                    table.touch(key);
                    table.set_deadline(bucket, at);
                    self.note(&self.shards[shard], key, at);
                }
                Ok(None)
            }
            RowChange::Value(Change::Keep) => Ok(None),
            #[cfg(all(feature = "persistence", feature = "key-watch"))]
            RowChange::MissingDelete => {
                let old = bucket.and_then(|b| table.remove(b));
                self.note_search_catalog(key, None);
                Ok(old)
            }
            RowChange::Value(Change::Delete) => {
                // A transaction may create and delete a key in its private
                // view. Its final tombstone must invalidate WATCH even when
                // the key was absent at admission.
                table.touch(key);
                Ok(bucket.and_then(|b| table.remove(b)))
            }
            RowChange::Value(Change::Put { value, expires_at }) => {
                let old = put(table, value, expires_at);
                self.note(&self.shards[shard], key, expires_at);
                Ok(old)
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
        // A plain pair has no publication callback or expired-row mask to
        // erase. Keep its typed result in the original call frame.
        if let [a, b] = keys {
            let _reclaim = super::access::ReclaimOnExit(self);
            return self.try_pair([a, b], |rows, _| f(rows), || {});
        }
        self.try_transaction_observed_with_publish(keys, |entries, _| f(entries), || {})
    }

    #[inline]
    pub(crate) fn try_transaction_observed_with_publish<
        R,
        C,
        W: OwnedBytes,
        T: Into<RowChange<W>>,
    >(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<EntryRef<'_, [u8]>>], u64) -> io::Result<(C, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R>
    where
        C: AsRef<[T]> + IntoIterator<Item = T>,
    {
        // Erase callback, publication hook and result type so the locking and
        // publication kernel is monomorphized per change container, not per caller.
        let mut result = None;
        let mut f = Some(f);
        let mut published = Some(published);
        let mut edit = |entries: &[Option<EntryRef<'_, [u8]>>], expired| {
            let (changes, value) = f.take().unwrap()(entries, expired)?;
            result = Some(value);
            Ok((changes, ()))
        };
        let mut publish = || published.take().unwrap()();
        self.try_transaction_observed_core(keys, &mut edit, &mut publish)?;
        Ok(result.unwrap())
    }

    // Already-erased durable edits can enter here without wrapping their
    // publication callback or storing another result of type ().
    #[inline(never)]
    pub(crate) fn try_transaction_observed_core<C, W: OwnedBytes, T: Into<RowChange<W>>>(
        &self,
        keys: &[&[u8]],
        f: &mut TransactionCallback<'_, C>,
        published: &mut dyn FnMut(),
    ) -> io::Result<()>
    where
        C: AsRef<[T]> + IntoIterator<Item = T>,
    {
        let _reclaim = super::access::ReclaimOnExit(self);
        if let [a, b] = keys {
            return self.try_pair([a, b], f, published);
        }
        self.try_other(keys, f, published)
    }

    #[inline(never)]
    fn try_other<R, C, W: OwnedBytes, T: Into<RowChange<W>>>(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<EntryRef<'_, [u8]>>], u64) -> io::Result<(C, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R>
    where
        C: AsRef<[T]> + IntoIterator<Item = T>,
    {
        // User result destructors run after the guards, including an error or
        // an unexpected unwind from the publication hook.
        let mut pending = None;
        if let [key] = keys {
            let route = self.write_route(key);
            let mut table = self.shards[route.1].table.write();
            let (bucket, entry) = table.locate(route.0, key, Instant::now).unzip();
            let expired = u64::from(bucket.is_some() && entry.flatten().is_none());
            let protected = entry.flatten().is_some_and(|row| row.no_evict);
            let (changes, out) = f(&[entry.flatten()], expired)?;
            let _ = pending.insert(out);
            if changes.as_ref().len() != 1 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "wrong transaction change count",
                ));
            }
            let change = changes.into_iter().next().unwrap();
            let retired = self.apply_change(
                &mut table,
                route,
                key,
                bucket,
                change.into().inherit(protected),
            )?;
            published();
            drop(table);
            drop(retired);
            return Ok(pending.take().unwrap());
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
        self.lock_write_routes(&routes, &order, &mut positions, |guard| locks.push(guard));
        let mut now = None;
        let mut expired = 0u64;
        let entries: SmallVec<[_; 4]> = keys
            .iter()
            .enumerate()
            .map(|(i, key)| {
                let row = locks[positions[i]].locate(routes[i].0, key, clock::cached(&mut now));
                if row.is_some_and(|(_, entry)| entry.is_none()) {
                    expired |= 1u64.checked_shl(i as u32).unwrap_or(0);
                }
                row.and_then(|(_, entry)| entry)
            })
            .collect();
        let protection: SmallVec<[bool; 4]> = entries
            .iter()
            .map(|row| row.is_some_and(|row| row.no_evict))
            .collect();
        let (changes, out) = f(&entries, expired)?;
        let _ = pending.insert(out);
        drop(entries);
        if changes.as_ref().len() != keys.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "wrong transaction change count",
            ));
        }
        let mut retired: SmallVec<[_; 4]> = SmallVec::new();
        for (i, change) in changes.into_iter().enumerate() {
            let change = change.into().inherit(protection[i]);
            if matches!(change, RowChange::Value(Change::Keep)) {
                continue;
            }
            let hash = routes[i].0;
            let t = &mut locks[positions[i]];
            // A prior write to this shard can relocate rows, including across banks.
            let bucket = t.find(hash, keys[i]);
            if let Some(old) = self.apply_change(t, routes[i], keys[i], bucket, change)? {
                retired.push(old);
            }
        }
        published();
        drop(locks);
        drop(retired);
        Ok(pending.take().unwrap())
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn snapshot_shard<R>(&self, index: usize, visit: impl FnOnce(&Table) -> R) -> R {
        visit(&self.shards[index].table.read())
    }

    #[cfg(all(test, feature = "persistence"))]
    pub(crate) fn with_locked_tables<R>(
        &self,
        f: impl FnOnce(&mut Vec<parking_lot::RwLockUpgradableReadGuard<'_, Table>>) -> R,
    ) -> R {
        // Only one checkpoint can acquire the first upgradable guard. All
        // guards exclude writers while still permitting ordinary readers.
        let mut tables: Vec<_> = self
            .shards
            .iter()
            .map(|s| s.table.upgradable_read())
            .collect();
        f(&mut tables)
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn exchange_committed(
        &self,
        key: &[u8],
        change: Change<Vec<u8>>,
        commit: impl FnOnce(&Change<Vec<u8>>, bool) -> io::Result<()>,
    ) -> io::Result<Option<Vec<u8>>> {
        let (h, shard) = self.write_route(key);
        let s = &self.shards[shard];
        let mut table = s.table.write();
        let located = table.locate(h, key, Instant::now);
        let live = located.is_some_and(|(_, e)| e.is_some());
        let no_evict = located.and_then(|(_, e)| e).is_some_and(|row| row.no_evict);
        let pos = located.map(|(b, _)| b);
        commit(&change, no_evict)?;
        let old = match change {
            Change::Keep => return Ok(None),
            Change::Delete => match pos {
                Some(b) if live => {
                    table.touch(key);
                    Some(table.take_live_at(b))
                }
                Some(b) if self.lazy_expiry_enabled() => {
                    table.touch(key);
                    table.remove(b)
                }
                Some(_) => None,
                None => None,
            },
            Change::Put { value, expires_at } => {
                let old = table.exchange_at(&self.hash, h, pos, key, value, expires_at);
                let new_bucket = table.find(h, key).unwrap();
                table.set_no_evict(new_bucket, no_evict);
                self.note(s, key, expires_at);
                old
            }
        };
        self.note_search_post_image(&table, h, key);
        drop(table);
        Ok(if live {
            old.map(|value| value.detached(key.len()))
        } else {
            None
        })
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn publish_borrowed(
        &self,
        table: &mut Table,
        h: u64,
        key: &[u8],
        value: &[u8],
    ) -> Option<super::table::RetiredPayload> {
        let old = table.upsert(&self.hash, h, key, value, None);
        self.note_search_catalog(key, Some(value));
        old
    }

    #[cfg(all(feature = "persistence", target_os = "linux"))]
    pub(crate) fn publish_put(
        &self,
        table: &mut Table,
        h: u64,
        key: &[u8],
        value: Vec<u8>,
        bucket: Option<super::table::Bucket>,
    ) -> Option<super::table::RetiredPayload> {
        let old = table.exchange_at(&self.hash, h, bucket, key, value, None);
        self.note_search_post_image(table, h, key);
        old
    }
}
