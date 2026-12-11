//! Atomic reads whose keys are discovered while a callback runs.
use super::{ByteStore, Table, clock};
use crate::{DuplicateKey, EntryRef, TransactionEdit};
use std::{io, time::Instant};

#[cfg(debug_assertions)]
type ScopeCallback<'a> =
    dyn FnMut(&dyn TransactionRead) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, ())> + 'a;
#[cfg(debug_assertions)]
type ScopeCommit<'a> =
    dyn FnMut(&dyn TransactionRead, &[(Vec<u8>, TransactionEdit)]) -> io::Result<()> + 'a;

pub type TransactionVisitor<'a> = dyn FnMut(&[u8], EntryRef<'_, [u8]>) -> io::Result<()> + 'a;

/// A borrowed view held under every shard's write guard.
///
/// A transaction may discover keys in any order. Values remain borrowed and
/// unchanged until the callback returns its edits. The callback must use this
/// view for all reads and must not re-enter the owning store.
pub trait TransactionRead {
    fn entry(&self, key: &[u8]) -> Option<EntryRef<'_, [u8]>>;
    /// True only for a physically present, expired row in this same snapshot.
    /// This is an observation; it must not reclaim or publish an event.
    /// Authoritative replay views keep those rows valid and return false.
    fn observed_entry(&self, key: &[u8]) -> (Option<EntryRef<'_, [u8]>>, bool) {
        (self.entry(key), false)
    }
    fn expired(&self, key: &[u8]) -> bool {
        self.observed_entry(key).1
    }
    fn command_time(&self) -> Instant;
    fn visit(&self, visitor: &mut TransactionVisitor<'_>) -> io::Result<()>;
    /// Borrow every retained key, including expired rows awaiting reclamation.
    /// This cold metadata view neither reads values nor observes an expiration.
    fn visit_stored_keys(&self, visitor: &mut dyn FnMut(&[u8]) -> io::Result<()>)
    -> io::Result<()>;
}

struct Locked<'a> {
    store: &'a ByteStore,
    tables: &'a [&'a Table],
    at: Instant,
    physical: bool,
}

impl TransactionRead for Locked<'_> {
    fn entry(&self, key: &[u8]) -> Option<EntryRef<'_, [u8]>> {
        let (hash, shard) = self.store.write_route(key);
        if self.physical {
            let table = self.tables[shard];
            return table
                .find(hash, key)
                .map(|bucket| table.physical_entry(bucket));
        }
        self.tables[shard]
            .locate(hash, key, clock::fixed(&self.at))
            .and_then(|(_, entry)| entry)
    }

    fn observed_entry(&self, key: &[u8]) -> (Option<EntryRef<'_, [u8]>>, bool) {
        if self.physical {
            // A replaying master's physical predecessors remain valid until
            // its explicit deletion. They must not trigger local reclamation.
            return (self.entry(key), false);
        }
        let (hash, shard) = self.store.write_route(key);
        match self.tables[shard].locate(hash, key, clock::fixed(&self.at)) {
            Some((_, entry)) => (entry, entry.is_none()),
            None => (None, false),
        }
    }

    fn command_time(&self) -> Instant {
        self.at
    }

    fn visit_stored_keys(
        &self,
        visitor: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        for table in self.tables {
            table.visit_rows(|(key, _, _, _)| visitor(key))?;
        }
        Ok(())
    }

    fn visit(&self, visitor: &mut TransactionVisitor<'_>) -> io::Result<()> {
        for table in self.tables {
            table.visit_rows(|(key, _value, expires_at, _no_evict)| {
                if self.physical || expires_at.is_none_or(|at| at > self.at) {
                    let hash = self.store.write_route(key).0;
                    let row = table
                        .find(hash, key)
                        .map(|bucket| table.physical_entry(bucket))
                        .expect("visited row remains guarded");
                    visitor(key, row)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

impl ByteStore {
    /// Refresh reduced capability ownership and retain all guards while the
    /// original single-shard commit kernel runs. Used only for a dirty queued
    /// Sync group; its accepted frames still share the original WAL barrier.
    #[cfg(all(feature = "persistence", not(feature = "search"), target_os = "linux"))]
    pub(crate) fn with_admission_guard<P, R>(
        &self,
        shard: usize,
        prepare: impl FnOnce(&dyn TransactionRead) -> P,
        run: impl FnOnce(super::TableWrite<'_>, P) -> R,
    ) -> R {
        let mut tables: Vec<_> = self.shards.iter().map(|s| Some(s.table.write())).collect();
        let views: Vec<_> = tables
            .iter()
            .map(|table| &**table.as_ref().unwrap())
            .collect();
        let read = Locked {
            store: self,
            tables: &views,
            at: Instant::now(),
            physical: false,
        };
        self.admission.refresh(&read);
        let prepared = prepare(&read);
        drop(read);
        drop(views);
        let selected = tables[shard].take().unwrap();
        run(selected, prepared)
    }

    /// Run one callback with a consistent, borrowed view of every key.
    ///
    /// This operation takes all shard guards in storage order. Prefer
    /// `transaction_edits` when the keys are already known. Each returned key
    /// must be distinct. An error leaves every row unchanged.
    pub fn transaction_scope<R>(
        &self,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        self.transaction_scope_with_publish(run, || {})
    }

    /// Run `published` after applying every edit and before releasing any shard
    /// guard, including a successful scope with no edits. It must not panic,
    /// re-enter this store, or wait for work that needs its guards. Rejected
    /// callbacks and invalid edits never invoke it.
    pub fn transaction_scope_with_publish<R>(
        &self,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.transaction_scope_after(run, |_, _| Ok(()), published)
    }

    /// Replay an authoritative transaction against physical predecessors,
    /// including expired rows that ordinary clients cannot see. The caller
    /// supplies the authority's explicit deletions and renewed deadlines.
    /// Validation, the commit callback and publication share this same view.
    pub fn transaction_replay_scope_with_publish<R>(
        &self,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.transaction_scope_mode_after(true, run, |_, _| Ok(()), published)
    }

    #[inline]
    pub(crate) fn transaction_scope_after<R>(
        &self,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
        commit: impl FnOnce(&dyn TransactionRead, &[(Vec<u8>, TransactionEdit)]) -> io::Result<()>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.transaction_scope_mode_after(false, run, commit, published)
    }

    #[inline]
    pub(crate) fn transaction_scope_mode_after<R>(
        &self,
        physical: bool,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
        commit: impl FnOnce(&dyn TransactionRead, &[(Vec<u8>, TransactionEdit)]) -> io::Result<()>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        let _reclaim = super::access::ReclaimOnExit(self);
        #[cfg(not(debug_assertions))]
        return self.transaction_scope_core(physical, run, commit, published);
        #[cfg(debug_assertions)]
        {
            let mut result = None;
            let mut run = Some(run);
            let mut commit = Some(commit);
            let mut published = Some(published);
            let mut edit = |read: &dyn TransactionRead| {
                let (edits, value) = run.take().unwrap()(read)?;
                result = Some(value);
                Ok((edits, ()))
            };
            let mut commit = |read: &dyn TransactionRead, edits: &[(Vec<u8>, TransactionEdit)]| {
                commit.take().unwrap()(read, edits)
            };
            let mut publish = || published.take().unwrap()();
            self.transaction_scope_core(
                physical,
                &mut edit as &mut ScopeCallback<'_>,
                &mut commit as &mut ScopeCommit<'_>,
                &mut publish as &mut dyn FnMut(),
            )?;
            Ok(result.unwrap())
        }
    }

    fn transaction_scope_core<R>(
        &self,
        physical: bool,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
        commit: impl FnOnce(&dyn TransactionRead, &[(Vec<u8>, TransactionEdit)]) -> io::Result<()>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        // A rejected result may own application-defined destructors. Declare
        // its owner before the guards so errors release every lock first.
        let mut pending = None;
        let mut tables: Vec<_> = self.shards.iter().map(|s| s.table.write()).collect();
        let views: Vec<_> = tables.iter().map(|table| &**table).collect();
        let read = Locked {
            store: self,
            tables: &views,
            at: Instant::now(),
            physical,
        };
        let _ = pending.insert(run(&read)?);
        let (edits, _) = pending.as_ref().unwrap();
        let mut ordered: Vec<_> = edits.iter().map(|(key, _)| key.as_slice()).collect();
        ordered.sort_unstable();
        if ordered.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, DuplicateKey));
        }
        let mut protection = Vec::with_capacity(edits.len());
        for (key, edit) in edits {
            let row = read.entry(key);
            TransactionEdit::validate(std::slice::from_ref(edit), &[row])?;
            protection.push(row.is_some_and(|row| row.no_evict));
        }
        commit(&read, edits)?;
        let edits = std::mem::take(&mut pending.as_mut().unwrap().0);
        drop(views);
        let mut retired = Vec::new();
        for ((key, edit), no_evict) in edits.into_iter().zip(protection) {
            let route = self.write_route(&key);
            let table = &mut tables[route.1];
            let bucket = table.find(route.0, &key);
            if let Some(value) = self.apply_change(
                table,
                route,
                &key,
                bucket,
                super::transaction::RowChange::from(edit).inherit(no_evict),
            ) {
                retired.push(value);
            }
        }
        published();
        drop(tables);
        drop(retired);
        Ok(pending.take().unwrap().1)
    }
}

#[cfg(test)]
mod replay_tests {
    use super::*;
    use std::{cell::Cell, collections::BTreeSet, time::Duration};

    #[test]
    fn replay_scope_borrows_expired_rows_in_every_layout_without_changing_normal_reads() {
        let store = ByteStore::new(4);
        let deadline = Instant::now() - Duration::from_secs(1);
        let values = [
            (b"short".to_vec(), b"value".to_vec()),
            (b"heap".to_vec(), vec![7; 256]),
            (
                b"long-key-larger-than-the-inline-key-width".to_vec(),
                b"long".to_vec(),
            ),
        ];
        for (key, value) in &values {
            store.put(key, value, Some(deadline)).unwrap();
        }
        store.set(b"live", b"kept");
        store
            .transaction_scope(|read| {
                for (key, _) in &values {
                    assert!(read.entry(key).is_none());
                    assert!(read.expired(key));
                }
                let mut seen = Vec::new();
                read.visit(&mut |key, _| {
                    seen.push(key.to_vec());
                    Ok(())
                })?;
                assert_eq!(seen, [b"live".to_vec()]);
                let mut retained = BTreeSet::new();
                read.visit_stored_keys(&mut |key| {
                    retained.insert(key.to_vec());
                    Ok(())
                })?;
                assert_eq!(retained.len(), 4);
                assert!(values.iter().all(|(key, _)| retained.contains(key)));
                assert!(read.expired(&values[0].0));
                Ok((vec![], ()))
            })
            .unwrap();
        let published = Cell::new(false);
        let rejected = store.transaction_scope_mode_after(
            true,
            |read| {
                let mut seen = BTreeSet::new();
                read.visit(&mut |key, _| {
                    seen.insert(key.to_vec());
                    Ok(())
                })?;
                assert_eq!(seen.len(), 4);
                for (key, value) in &values {
                    let (entry, expired) = read.observed_entry(key);
                    let entry = entry.unwrap();
                    assert_eq!(entry.value, value);
                    assert_eq!(entry.expires_at, Some(deadline));
                    assert!(!expired);
                }
                Ok((
                    values
                        .iter()
                        .map(|(key, _)| (key.clone(), TransactionEdit::Expiration(None)))
                        .collect(),
                    (),
                ))
            },
            |read, _| {
                assert!(read.entry(&values[0].0).is_some());
                Err(io::Error::other("reject replay commit"))
            },
            || published.set(true),
        );
        assert!(rejected.is_err());
        assert!(!published.get());
        assert_eq!(store.resident_len(), 4);
        store
            .transaction_replay_scope_with_publish(
                |read| {
                    for (key, value) in &values {
                        assert_eq!(read.entry(key).unwrap().value, value);
                    }
                    Ok((
                        values
                            .iter()
                            .map(|(key, _)| (key.clone(), TransactionEdit::Expiration(None)))
                            .collect(),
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
                    published.set(true);
                },
            )
            .unwrap();
        assert!(published.get());
        for (key, value) in &values {
            store.read_entry(key, |entry| {
                let entry = entry.unwrap();
                assert_eq!(entry.value, value);
                assert_eq!(entry.expires_at, None);
            });
        }
    }
}
