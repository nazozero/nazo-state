//! Atomic reads whose keys are discovered while a callback runs.
use super::{ByteStore, Table};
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
    fn observed_entry(&self, key: &[u8]) -> (Option<EntryRef<'_, [u8]>>, bool) {
        (self.entry(key), false)
    }
    fn expired(&self, key: &[u8]) -> bool {
        self.observed_entry(key).1
    }
    fn command_time(&self) -> Instant;
    fn visit(&self, visitor: &mut TransactionVisitor<'_>) -> io::Result<()>;
}

struct Locked<'a> {
    store: &'a ByteStore,
    tables: &'a [&'a Table],
    at: Instant,
}

impl TransactionRead for Locked<'_> {
    fn entry(&self, key: &[u8]) -> Option<EntryRef<'_, [u8]>> {
        let (hash, shard) = self.store.write_route(key);
        self.tables[shard]
            .locate(hash, key, || self.at)
            .and_then(|(_, entry)| entry)
    }

    fn observed_entry(&self, key: &[u8]) -> (Option<EntryRef<'_, [u8]>>, bool) {
        let (hash, shard) = self.store.write_route(key);
        match self.tables[shard].locate(hash, key, || self.at) {
            Some((_, entry)) => (entry, entry.is_none()),
            None => (None, false),
        }
    }

    fn command_time(&self) -> Instant {
        self.at
    }

    fn visit(&self, visitor: &mut TransactionVisitor<'_>) -> io::Result<()> {
        for table in self.tables {
            table.visit_rows(|(key, value, expires_at)| {
                if expires_at.is_none_or(|at| at > self.at) {
                    visitor(key, EntryRef { value, expires_at })?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

impl ByteStore {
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

    #[inline]
    pub(crate) fn transaction_scope_after<R>(
        &self,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
        commit: impl FnOnce(&dyn TransactionRead, &[(Vec<u8>, TransactionEdit)]) -> io::Result<()>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        #[cfg(not(debug_assertions))]
        return self.transaction_scope_core(run, commit, published);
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
                &mut edit as &mut ScopeCallback<'_>,
                &mut commit as &mut ScopeCommit<'_>,
                &mut publish as &mut dyn FnMut(),
            )?;
            Ok(result.unwrap())
        }
    }

    fn transaction_scope_core<R>(
        &self,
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
        };
        let _ = pending.insert(run(&read)?);
        let (edits, _) = pending.as_ref().unwrap();
        let mut ordered: Vec<_> = edits.iter().map(|(key, _)| key.as_slice()).collect();
        ordered.sort_unstable();
        if ordered.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, DuplicateKey));
        }
        for (key, edit) in edits {
            TransactionEdit::validate(std::slice::from_ref(edit), &[read.entry(key)])?;
        }
        commit(&read, edits)?;
        let edits = std::mem::take(&mut pending.as_mut().unwrap().0);
        drop(views);
        let mut retired = Vec::new();
        for (key, edit) in edits {
            let route = self.write_route(&key);
            let table = &mut tables[route.1];
            let bucket = table.find(route.0, &key);
            if let Some(value) = self.apply_change(table, route, &key, bucket, edit.into()) {
                retired.push(value);
            }
        }
        published();
        drop(tables);
        drop(retired);
        Ok(pending.take().unwrap().1)
    }
}
