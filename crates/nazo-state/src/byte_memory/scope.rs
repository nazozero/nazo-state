//! Atomic reads whose keys are discovered while a callback runs.
use super::{ByteStore, Table, clock};
use crate::time::Instant;
use crate::{DuplicateKey, EntryRef, TransactionEdit};
use std::io;

type ScopeCallback<'a> =
    dyn FnMut(&dyn TransactionRead) -> io::Result<Vec<(Vec<u8>, TransactionEdit)>> + 'a;
type ScopeCommit<'a> =
    dyn FnMut(&dyn TransactionRead, &[(Vec<u8>, TransactionEdit)]) -> io::Result<()> + 'a;

pub type TypeVisitor<'a> = dyn FnMut(&[u8], &[u8]) -> io::Result<()> + 'a;
pub type TransactionVisitor<'a> = dyn FnMut(&[u8], EntryRef<'_, [u8]>) -> io::Result<()> + 'a;

/// A borrowed view held under every shard's write guard.
///
/// A transaction may discover keys in any order. Values remain borrowed and
/// unchanged until the callback returns its edits. The callback must use this
/// view for all reads and must not re-enter the owning store.
pub trait TransactionRead {
    /// View a row without requesting the contiguous image of a resident set.
    fn scope_entry(&self, key: &[u8]) -> super::ScopeEntry<'_> {
        super::ScopeEntry::Bytes(self.entry(key))
    }
    /// Can a known Set remain a Set without consulting a document index?
    #[doc(hidden)]
    fn permits_set_delta(&self, _key: &[u8]) -> bool {
        false
    }
    /// Prepare byte-encoded Set inputs once, before
    /// taking overlay borrows. A view without resident support stays byte-only.
    #[doc(hidden)]
    fn prepare_set_peers(&self, _keys: &mut dyn Iterator<Item = &[u8]>) {}
    /// Empty predecessor for a missing peer of a multi-set operation.
    /// Implementations without overlay support use their normal byte path.
    fn vacant_set(&self) -> Option<super::ScopeEntry<'_>> {
        None
    }
    /// Empty predecessor for a vector set created in this scope.
    #[cfg(feature = "vector")]
    fn vacant_vector(&self) -> Option<super::ScopeEntry<'_>> {
        None
    }
    fn set_view(&self, key: &[u8]) -> crate::native::SetView<'_> {
        crate::native::SetView::Bytes(self.entry(key).map(|entry| entry.value))
    }
    fn entry(&self, key: &[u8]) -> Option<EntryRef<'_, [u8]>>;
    /// Propagate a failed load before invoking user code or making external changes.
    fn try_entry(&self, key: &[u8]) -> io::Result<Option<EntryRef<'_, [u8]>>> {
        Ok(self.entry(key))
    }
    /// Observe presence and deadline without materializing an on-disk value.
    fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        Ok(self.try_entry(key)?.map(|entry| entry.expires_at))
    }
    /// True only for a physically present, expired row in this same snapshot.
    /// This is an observation; it must not reclaim or publish an event.
    /// Authoritative replay views keep those rows valid and return false.
    fn observed_entry(&self, key: &[u8]) -> (Option<EntryRef<'_, [u8]>>, bool) {
        (self.entry(key), false)
    }
    /// Observe a predecessor without interpreting a failed load as absence.
    fn try_observed_entry(&self, key: &[u8]) -> io::Result<(Option<EntryRef<'_, [u8]>>, bool)> {
        let row = self.try_entry(key)?;
        Ok((row, row.is_none() && self.expired(key)))
    }
    fn expired(&self, key: &[u8]) -> bool {
        self.observed_entry(key).1
    }
    fn command_time(&self) -> Instant;
    fn visit(&self, visitor: &mut TransactionVisitor<'_>) -> io::Result<()>;
    /// The second argument may contain only the native type header.
    fn visit_live_types(&self, visitor: &mut TypeVisitor<'_>) -> io::Result<()> {
        self.visit(&mut |key, row| visitor(key, row.value))
    }
    /// Filter on key and native type before loading each selected value.
    fn visit_matching(
        &self,
        include: &dyn Fn(&[u8], &[u8]) -> bool,
        visitor: &mut TransactionVisitor<'_>,
    ) -> io::Result<()> {
        self.visit(&mut |key, row| {
            if include(key, row.value) {
                visitor(key, row)?;
            }
            Ok(())
        })
    }
    /// Test physically retained keys, including expired rows. The predicate
    /// stops at its first match and must not re-enter the store.
    fn any_stored_key(&self, predicate: &mut dyn FnMut(&[u8]) -> bool) -> io::Result<bool> {
        let mut found = false;
        self.visit_stored_keys(&mut |key| {
            found = found || predicate(key);
            Ok(())
        })?;
        Ok(found)
    }
    /// Borrow every retained key, including expired rows awaiting reclamation.
    /// This cold metadata view neither reads values nor observes an expiration.
    fn visit_stored_keys(&self, visitor: &mut dyn FnMut(&[u8]) -> io::Result<()>)
    -> io::Result<()>;
}

use super::table::resident::Container;
type SetPeers = std::cell::OnceCell<std::collections::BTreeMap<Vec<u8>, Box<Container>>>;
struct Locked<'a> {
    peers: &'a SetPeers,
    store: &'a ByteStore,
    tables: &'a [&'a Table],
    subset: &'a [usize],
    empty: std::cell::OnceCell<Box<super::NativeSet>>,
    at: Instant,
    physical: bool,
}

// Only an internal document plan may restrict a scope. The public
// TransactionRead callback always owns all shards.
fn slot(ids: &[usize], id: usize) -> usize {
    if ids.is_empty() {
        id
    } else {
        ids.binary_search(&id).expect("undeclared document shard")
    }
}
impl Locked<'_> {
    fn bucket_entry<'a>(
        &self,
        table: &'a Table,
        bucket: super::table::Bucket,
    ) -> Option<EntryRef<'a, [u8]>> {
        if self.physical {
            Some(table.physical_entry(bucket))
        } else {
            table.entry(bucket, clock::fixed(&self.at))
        }
    }
    fn table(&self, id: usize) -> &Table {
        self.tables[slot(self.subset, id)]
    }
}
impl TransactionRead for Locked<'_> {
    fn permits_set_delta(&self, key: &[u8]) -> bool {
        !ByteStore::search_metadata_key(key) && !self.store.set_delta_blocked(key)
    }
    fn prepare_set_peers(&self, keys: &mut dyn Iterator<Item = &[u8]>) {
        self.peers.get_or_init(|| {
            keys.filter_map(|key| {
                let (hash, id) = self.store.write_route(key);
                let t = self.table(id);
                let b = t.find(hash, key)?;
                if ByteStore::search_metadata_key(key) {
                    return None;
                }
                let temp = if let Some(s) = t.prepare_set(b, key, &self.store.totals, 1) {
                    Container::Set(*s)
                } else if let Some(z) = t.prepare_sequence(b, key, &self.store.totals, true) {
                    Container::Sequence(*z)
                } else if let Some(z) = t.prepare_zset(b, key, &self.store.totals) {
                    Container::ZSet(*z)
                } else {
                    Container::Hash(*t.prepare_hash(b, key, &self.store.totals)?)
                };
                Some((key.to_vec(), Box::new(temp)))
            })
            .collect()
        });
    }
    #[cfg(feature = "vector")]
    fn vacant_vector(&self) -> Option<super::ScopeEntry<'_>> {
        Some(self.store.vacant_vector())
    }
    fn vacant_set(&self) -> Option<super::ScopeEntry<'_>> {
        Some(super::ScopeEntry::Set {
            base: self
                .empty
                .get_or_init(|| super::NativeSet::empty(&[], &self.store.totals)),
            expires_at: None,
            no_evict: false,
            access: self.store.local_access(0),
        })
    }
    fn scope_entry(&self, key: &[u8]) -> super::ScopeEntry<'_> {
        let (hash, id) = self.store.write_route(key);
        let t = self.table(id);
        let Some(b) = t.find(hash, key) else {
            return super::ScopeEntry::Bytes(None);
        };
        if let Some(row) = t.scope_set(
            b,
            self.store,
            self.peers.get().and_then(|m| m.get(key)).map(Box::as_ref),
        ) {
            if !self.physical && row.deadline().is_some_and(|at| at <= self.at) {
                return super::ScopeEntry::Bytes(None);
            }
            return row;
        }
        super::ScopeEntry::Bytes(self.bucket_entry(t, b))
    }
    fn set_view(&self, key: &[u8]) -> crate::native::SetView<'_> {
        let (hash, shard) = self.store.write_route(key);
        let t = self.table(shard);
        let Some(b) = t.find(hash, key) else {
            return crate::native::SetView::Bytes(None);
        };
        if let Some(s) = t.resident(b)
            && !s.has_terms()
        {
            if !self.physical {
                if t.bucket_deadline(b).is_some_and(|at| at <= self.at) {
                    return crate::native::SetView::Bytes(None);
                }
                t.observe_bucket(b);
            }
            return crate::native::SetView::Resident(s);
        }
        crate::native::SetView::Bytes(self.bucket_entry(t, b).map(|e| e.value))
    }

    fn entry(&self, key: &[u8]) -> Option<EntryRef<'_, [u8]>> {
        self.observed_entry(key).0
    }

    fn observed_entry(&self, key: &[u8]) -> (Option<EntryRef<'_, [u8]>>, bool) {
        let (hash, shard) = self.store.write_route(key);
        let table = self.table(shard);
        if self.physical {
            // A replaying master's physical predecessors remain valid until
            // its explicit deletion. They must not trigger local reclamation.
            let entry = table
                .find(hash, key)
                .map(|bucket| table.physical_entry(bucket));
            return (entry, false);
        }
        match table.locate(hash, key, clock::fixed(&self.at)) {
            Some((_, entry)) => (entry, entry.is_none()),
            None => (None, false),
        }
    }

    fn try_observed_entry(&self, key: &[u8]) -> io::Result<(Option<EntryRef<'_, [u8]>>, bool)> {
        // The resident table locates a missing or expired row in one probe.
        Ok(self.observed_entry(key))
    }

    fn command_time(&self) -> Instant {
        self.at
    }

    fn any_stored_key(&self, predicate: &mut dyn FnMut(&[u8]) -> bool) -> io::Result<bool> {
        Ok(self
            .tables
            .iter()
            .any(|table| table.any_stored_key(predicate)))
    }

    fn visit_stored_keys(
        &self,
        visitor: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        for table in self.tables {
            table.visit_payloads(|key, _, _, _| visitor(key))?;
        }
        Ok(())
    }

    fn visit(&self, visitor: &mut TransactionVisitor<'_>) -> io::Result<()> {
        let at = (!self.physical).then_some(self.at);
        for table in self.tables {
            table.visit_entries(at, visitor)?;
        }
        Ok(())
    }
}

impl TransactionEdit {
    // A complete replacement owns its metadata. Diffing it against a discarded
    // native collection would serialize every deleted member on a reset.
    pub(crate) fn scope_predecessor<'a>(
        &self,
        read: &'a dyn TransactionRead,
        key: &[u8],
    ) -> Option<EntryRef<'a, [u8]>> {
        match self {
            Self::ContainerDelta(_)
            | Self::Access(_)
            | Self::Value(crate::Change::Keep | crate::Change::Delete)
            | Self::Touch => None,
            Self::Put { .. } => match read.scope_entry(key) {
                super::ScopeEntry::Bytes(row) => row,
                _ => None,
            },
            _ => read.entry(key),
        }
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
        self.transaction_scope_mode_after(false, run, |_, _| Ok(()), published)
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

    #[cfg(test)]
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
        self.transaction_on_shards(physical, &[], run, commit, |_| {}, published)
    }

    #[inline]
    pub(crate) fn transaction_on_shards<R>(
        &self,
        physical: bool,
        subset: &[usize],
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
        commit: impl FnOnce(&dyn TransactionRead, &[(Vec<u8>, TransactionEdit)]) -> io::Result<()>,
        mut on_apply_error: impl FnMut(&io::Error),
        published: impl FnOnce(),
    ) -> io::Result<R> {
        let mut result = None;
        let mut run = Some(run);
        let mut commit = Some(commit);
        let mut published = Some(published);
        let mut edit = |read: &dyn TransactionRead| {
            let (edits, value) = run.take().unwrap()(read)?;
            result = Some(value);
            Ok(edits)
        };
        let mut commit = |read: &dyn TransactionRead, edits: &[(Vec<u8>, TransactionEdit)]| {
            commit.take().unwrap()(read, edits)
        };
        let mut publish = || published.take().unwrap()();
        self.transaction_scope_core(
            physical,
            subset,
            &mut edit as &mut ScopeCallback<'_>,
            &mut commit as &mut ScopeCommit<'_>,
            &mut on_apply_error,
            &mut publish as &mut dyn FnMut(),
        )?;
        Ok(result.unwrap())
    }

    #[inline(never)]
    pub(crate) fn transaction_scope_core(
        &self,
        physical: bool,
        subset: &[usize],
        run: &mut ScopeCallback<'_>,
        commit: &mut ScopeCommit<'_>,
        on_apply_error: &mut dyn FnMut(&io::Error),
        published: &mut dyn FnMut(),
    ) -> io::Result<()> {
        let _reclaim = super::access::ReclaimOnExit(self);
        // A rejected result may own application-defined destructors. Declare
        // its owner before the guards so errors release every lock first.
        let mut pending = None;
        let mut peers = SetPeers::new();
        let mut tables: Vec<_> = if subset.is_empty() {
            self.shards.iter().map(|s| s.table.write()).collect()
        } else {
            subset
                .iter()
                .map(|&i| self.shards[i].table.write())
                .collect()
        };
        let views: Vec<_> = tables.iter().map(|table| &**table).collect();
        let read = Locked {
            peers: &peers,
            store: self,
            tables: &views,
            subset,
            empty: Default::default(),
            at: Instant::now(),
            physical,
        };
        let _ = pending.insert(run(&read)?);
        let edits = pending.as_ref().unwrap();
        let mut ordered: Vec<_> = edits.iter().map(|(key, _)| key.as_slice()).collect();
        ordered.sort_unstable();
        if ordered.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, DuplicateKey));
        }
        let mut protection = Vec::with_capacity(edits.len());
        for (key, edit) in edits {
            if matches!(edit, TransactionEdit::Access(_)) {
                protection.push(false);
                continue;
            }
            if let TransactionEdit::ContainerDelta(delta) = edit {
                // A Set never enters the document index. A matching Hash
                // must have staged its secondary records in this same scope.
                if !read.permits_set_delta(key)
                    || (delta.needs_projection() && self.set_needs_index(key))
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "index requires document staging",
                    ));
                }
                delta.validate(read.scope_entry(key))?;
                protection.push(false);
                continue;
            }
            let row = edit.scope_predecessor(&read, key);
            TransactionEdit::validate(std::slice::from_ref(edit), &[row])?;
            protection.push(row.is_some_and(|row| row.no_evict));
        }
        commit(&read, edits)?;
        let edits = pending.take().unwrap();
        drop(read);
        drop(views);
        let mut retired = Vec::new();
        for ((key, mut edit), no_evict) in edits.into_iter().zip(protection) {
            let route = self.write_route(&key);
            let table = &mut tables[slot(subset, route.1)];
            let bucket = table.find(route.0, &key);
            // Reuse a validated directory on first access. Never install a
            // speculative base on failure, deletion or a byte replacement.
            let mut temp = None;
            if matches!(
                edit,
                TransactionEdit::ContainerDelta(_) | TransactionEdit::Access(_)
            ) && let Some(map) = peers.get_mut()
            {
                if map.get(&key).is_some_and(|slot| match &**slot {
                    Container::Set(s) => s.should_promote(),
                    Container::Sequence(_) | Container::Hash(_) | Container::ZSet(_) => true,
                    #[cfg(feature = "vector")]
                    Container::Vector(_) => true,
                }) {
                    let native = map.remove(&key).unwrap();
                    let previous =
                        table.install_directory(bucket.expect("validated container"), *native);
                    retired.push(super::table::RetiredPayload::Raw(previous));
                } else {
                    if let Some(Container::Set(s)) = map.get_mut(&key).map(Box::as_mut) {
                        temp = Some(s)
                    }
                }
            }
            if !self.prepare_container_edit(table, bucket, &key, temp, &mut edit) {
                continue;
            }
            if let Some(value) = self
                .apply_change(
                    table,
                    route,
                    &key,
                    bucket,
                    super::transaction::RowChange::from(edit).inherit(no_evict),
                )
                .inspect_err(&mut *on_apply_error)?
            {
                retired.push(value);
            }
        }
        published();
        drop(tables);
        drop(retired);
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/byte_memory/scope/replay_tests.rs"]
mod replay_tests;
