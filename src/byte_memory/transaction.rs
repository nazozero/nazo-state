//! Publication and snapshot primitives shared by volatile and journaled byte operations.
use super::{ByteStore, HashBytes, Table, clock, table::Bucket};
use crate::{Change, DuplicateKey, EntryRef, OwnedBytes};
use smallvec::SmallVec;
use std::{io, time::Instant};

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
mod publication_tests {
    use super::*;
    use crate::TransactionEdit;
    use std::{cell::Cell, collections::BTreeSet};

    #[cfg(any(feature = "persistence", feature = "search"))]
    #[test]
    fn snapshot_publication_is_atomic_even_for_empty_replacements() {
        let store = ByteStore::new(4);
        store.set(b"obsolete", b"old");
        let make = || SnapshotEntry {
            no_evict: false,
            key: b"new".to_vec(),
            value: b"next".to_vec(),
            expires_at: None,
        };
        assert!(
            store
                .replace_snapshot_after(
                    vec![make()],
                    |_, _| Err(io::Error::other("rejected snapshot journal")),
                    || panic!("rejected replacement notified"),
                )
                .is_err()
        );
        assert_eq!(store.get_owned(b"obsolete").as_deref(), Some(&b"old"[..]));
        assert!(store.get_owned(b"new").is_none());
        assert!(
            store
                .replace_snapshot_with_publish(vec![make(), make()], || panic!(
                    "duplicate snapshot notified"
                ))
                .is_err()
        );
        for entries in [vec![make()], vec![], vec![]] {
            let called = Cell::new(false);
            store
                .replace_snapshot_with_publish(entries, || {
                    assert!(
                        store
                            .shards
                            .iter()
                            .all(|shard| shard.table.try_read().is_none())
                    );
                    called.set(true);
                })
                .unwrap();
            assert!(called.get());
            assert!(store.get_owned(b"obsolete").is_none());
        }
        assert_eq!(store.resident_len(), 0);
    }

    #[test]
    fn publication_hook_keeps_each_affected_guard_for_zero_one_two_and_many_keys() {
        let store = ByteStore::new(4);
        let mut keys = vec![None; store.shards.len()];
        for n in 0u32.. {
            let key = n.to_le_bytes().to_vec();
            let shard = store.write_route(&key).1;
            keys[shard].get_or_insert(key);
            if keys.iter().all(Option::is_some) {
                break;
            }
        }
        let keys: Vec<_> = keys.into_iter().map(Option::unwrap).collect();
        for count in 0..=keys.len() {
            let keys: Vec<_> = keys[..count].iter().map(Vec::as_slice).collect();
            let affected: BTreeSet<_> = keys.iter().map(|key| store.write_route(key).1).collect();
            for keep in [false, true] {
                let called = Cell::new(0);
                let result = store
                    .transaction_edits_with_publish(
                        &keys,
                        |_| {
                            Ok((
                                keys.iter()
                                    .map(|_| {
                                        if keep {
                                            Change::Keep.into()
                                        } else {
                                            Change::set(b"committed".to_vec()).into()
                                        }
                                    })
                                    .collect(),
                                42,
                            ))
                        },
                        || {
                            called.set(called.get() + 1);
                            for (index, shard) in store.shards.iter().enumerate() {
                                assert_eq!(
                                    shard.table.try_read().is_none(),
                                    affected.contains(&index)
                                );
                            }
                        },
                    )
                    .unwrap();
                assert_eq!(result, 42);
                assert_eq!(called.get(), 1);
                for key in &keys {
                    assert_eq!(store.get_owned(key).as_deref(), Some(&b"committed"[..]));
                }
            }
        }
    }

    #[test]
    fn scope_publication_hook_follows_edits_and_keeps_all_guards_even_without_edits() {
        let store = ByteStore::new(4);
        for empty in [false, true] {
            let called = Cell::new(false);
            store
                .transaction_scope_with_publish(
                    |_| {
                        Ok((
                            if empty {
                                vec![]
                            } else {
                                vec![
                                    (b"a".to_vec(), Change::set(b"new".to_vec()).into()),
                                    (b"b".to_vec(), Change::set(b"other".to_vec()).into()),
                                ]
                            },
                            (),
                        ))
                    },
                    || {
                        assert!(
                            store
                                .shards
                                .iter()
                                .all(|shard| shard.table.try_read().is_none())
                        );
                        called.set(true);
                    },
                )
                .unwrap();
            assert!(called.get());
            assert_eq!(store.get_owned(b"a").as_deref(), Some(&b"new"[..]));
            assert_eq!(store.get_owned(b"b").as_deref(), Some(&b"other"[..]));
        }
    }

    #[test]
    fn rejection_never_runs_publication_and_result_destructors_run_after_guards() {
        struct ResultDrop<'a>(&'a ByteStore, &'a Cell<bool>);
        impl Drop for ResultDrop<'_> {
            fn drop(&mut self) {
                assert!(
                    self.0
                        .shards
                        .iter()
                        .all(|shard| shard.table.try_read().is_some())
                );
                self.1.set(true);
            }
        }
        let store = ByteStore::new(4);
        for scoped in [false, true] {
            let dropped = Cell::new(false);
            let result = if scoped {
                store.transaction_scope_with_publish(
                    |_| {
                        Ok((
                            vec![(b"missing".to_vec(), TransactionEdit::Expiration(None))],
                            ResultDrop(&store, &dropped),
                        ))
                    },
                    || panic!("invalid scope must not publish"),
                )
            } else {
                store.transaction_edits_with_publish(
                    &[b"missing"],
                    |_| {
                        Ok((
                            vec![TransactionEdit::Expiration(None)],
                            ResultDrop(&store, &dropped),
                        ))
                    },
                    || panic!("invalid edits must not publish"),
                )
            };
            assert!(result.is_err());
            assert!(dropped.get());
        }
        assert!(
            store
                .transaction_scope_with_publish::<()>(
                    |_| Err(io::Error::other("abort")),
                    || panic!("rejected scope must not publish")
                )
                .is_err()
        );
        assert!(
            store
                .transaction_edits_with_publish::<()>(
                    &[b"a"],
                    |_| Err(io::Error::other("abort")),
                    || panic!("rejected callback must not publish")
                )
                .is_err()
        );
        assert!(
            store
                .transaction_edits_with_publish::<()>(
                    &[b"a", b"a"],
                    |_| panic!("duplicate keys"),
                    || panic!("duplicate transaction must not publish")
                )
                .is_err()
        );
        assert!(
            store
                .transaction_scope_with_publish(
                    |_| Ok((
                        vec![
                            (b"a".to_vec(), TransactionEdit::Touch),
                            (b"a".to_vec(), TransactionEdit::Touch)
                        ],
                        ()
                    )),
                    || panic!("duplicate scope must not publish")
                )
                .is_err()
        );
    }

    #[cfg(feature = "key-watch")]
    #[test]
    fn all_row_publications_precede_the_scope_notification() {
        use std::sync::{Arc, Mutex};
        let store = ByteStore::new(4);
        let events = Arc::new(Mutex::new(Vec::new()));
        let observed = events.clone();
        let observer: Arc<crate::KeyObserver> = Arc::new(move |key, _| {
            observed.lock().unwrap().push(key.to_vec());
        });
        store.observe_keys(&observer);
        store
            .transaction_scope_with_publish(
                |_| {
                    Ok((
                        vec![
                            (b"a".to_vec(), Change::set(vec![1]).into()),
                            (b"b".to_vec(), Change::set(vec![2]).into()),
                        ],
                        (),
                    ))
                },
                || {
                    assert_eq!(*events.lock().unwrap(), [b"a".to_vec(), b"b".to_vec()]);
                    events.lock().unwrap().push(b"published".to_vec());
                },
            )
            .unwrap();
        assert_eq!(events.lock().unwrap().last().unwrap(), b"published");
    }
}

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
            table.visit_rows(|(key, _, _, _)| {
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
                RowChange::Put {
                    value: row.value,
                    expires_at: row.expires_at,
                    no_evict: row.no_evict,
                    access: Default::default(),
                },
            ) {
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
        let mut rejected = None;
        self.try_transaction_with_publish(
            keys,
            |entries| {
                let (edits, result) = edit(entries)?;
                if let Err(error) = crate::TransactionEdit::validate(&edits, entries) {
                    rejected = Some(result);
                    return Err(error);
                }
                Ok((edits, result))
            },
            published,
        )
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
        if keys.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::TooManyWriteKeys,
            ));
        }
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
                && table.resident(bucket).is_none()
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
            );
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
    ) -> Option<super::table::RetiredPayload> {
        match &change {
            RowChange::Value(Change::Delete) => self.note_search_catalog(key, None),
            RowChange::Value(Change::Put { value, .. })
            | RowChange::Put { value, .. }
            | RowChange::Representation { value, .. } => {
                self.note_search_catalog(key, Some(value.as_ref()))
            }
            _ => {}
        }
        match change {
            RowChange::ContainerDelta(d) => self.apply_container(
                table,
                (hash, shard),
                key,
                bucket.expect("validated container"),
                &d,
            ),
            RowChange::Patch { patch, access } => {
                let bucket = bucket.expect("validated live patch predecessor");
                let retired = self.apply_patch(table, key, bucket, &patch);
                if let Some(word) = access.word() {
                    table.set_access_word(bucket, word);
                }
                retired
            }
            RowChange::Metadata {
                expires_at,
                no_evict,
            } => {
                let bucket = bucket.expect("metadata edit has a live predecessor");
                table.touch(key);
                if table.physical_entry(bucket).expires_at != expires_at {
                    table.set_deadline(bucket, expires_at);
                    self.note(&self.shards[shard], key, expires_at);
                }
                table.set_no_evict(bucket, no_evict);
                None
            }
            RowChange::Put {
                value,
                expires_at,
                no_evict,
                access,
            } => {
                let old = if W::OWNS_BUFFER {
                    table.put_owned(&self.hash, hash, bucket, key, value.into(), expires_at)
                } else {
                    table.put(&self.hash, hash, bucket, key, value.as_ref(), expires_at)
                };
                let destination = table.find(hash, key).unwrap();
                table.set_no_evict(destination, no_evict);
                if let Some(word) = access.word() {
                    table.set_access_word(destination, word);
                }
                self.note(&self.shards[shard], key, expires_at);
                old
            }
            RowChange::Touch => {
                table.invalidate(key);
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
            RowChange::MissingDelete => {
                let old = bucket.and_then(|b| table.remove(b));
                self.note_search_catalog(key, None);
                old
            }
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
        // A plain pair has no publication callback or expired-row mask to
        // erase. Keep its typed result in the original call frame.
        if let [a, b] = keys {
            let _reclaim = super::access::ReclaimOnExit(self);
            return self.try_pair([a, b], |rows, _| f(rows), || {});
        }
        self.try_transaction_with_publish(keys, f, || {})
    }

    pub(crate) fn try_transaction_with_publish<R, C, W: OwnedBytes, T: Into<RowChange<W>>>(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(C, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R>
    where
        C: AsRef<[T]> + IntoIterator<Item = T>,
    {
        self.try_transaction_observed_with_publish(keys, |entries, _| f(entries), published)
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
        let _reclaim = super::access::ReclaimOnExit(self);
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
        self.try_transaction_observed_core(
            keys,
            &mut edit as &mut TransactionCallback<'_, C>,
            &mut publish as &mut dyn FnMut(),
        )?;
        Ok(result.unwrap())
    }

    #[inline(never)]
    fn try_transaction_observed_core<R, C, W: OwnedBytes, T: Into<RowChange<W>>>(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<EntryRef<'_, [u8]>>], u64) -> io::Result<(C, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R>
    where
        C: AsRef<[T]> + IntoIterator<Item = T>,
    {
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
            );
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
        for group in order.chunk_by(|&a, &b| routes[a].1 == routes[b].1) {
            let pos = locks.len();
            locks.push(self.shards[routes[group[0]].1].table.write());
            for &i in group {
                positions[i] = pos;
            }
        }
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
            if let Some(old) = self.apply_change(t, routes[i], keys[i], bucket, change) {
                retired.push(old);
            }
        }
        published();
        drop(locks);
        drop(retired);
        Ok(pending.take().unwrap())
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
                Some(b) => table.remove(b),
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

    #[cfg(all(feature = "persistence", target_os = "linux"))]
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
