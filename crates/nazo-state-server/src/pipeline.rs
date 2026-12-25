//! Private transaction view for MULTI/EXEC.
use crate::engine::Engine;
#[cfg(feature = "search")]
use nazo_state::native::NativeBackend;
use nazo_state::{Change, EntryRef};
use std::{cell::RefCell, io, time::Instant};

pub(super) trait Rows {
    fn set_access(&mut self, index: usize, state: nazo_state::AccessMetadata) -> io::Result<()>;
    /// Give a private word a shareable counter before lending its row to a
    /// nested operation. Preparing the counter does not observe the key.
    fn track_access(
        &mut self,
        index: usize,
        memory: Option<&dyn nazo_state::MemoryIntrospection>,
    ) -> io::Result<()> {
        if memory.is_none_or(|memory| {
            matches!(
                memory.access_config().mode,
                nazo_state::AccessMode::Disabled | nazo_state::AccessMode::Lrm
            )
        }) {
            return Ok(());
        }
        let word = self
            .entry(index)
            .filter(|row| row.access.is_none())
            .map(|row| row.access_word);
        if let Some(state) =
            word.and_then(|word| memory.and_then(|memory| memory.track_access(word)))
        {
            self.set_access(index, nazo_state::AccessMetadata::Tracked(state))?;
        }
        Ok(())
    }
    fn dynamic_keys(&self) -> bool {
        false
    }
    fn lookup(&self, _key: &[u8]) -> Option<EntryRef<'_, [u8]>> {
        None
    }
    #[cfg(not(feature = "search"))]
    fn observed_lookup(&self, key: &[u8]) -> (Option<EntryRef<'_, [u8]>>, bool) {
        (self.lookup(key), false)
    }
    fn resolve(&mut self, key: &[u8]) -> io::Result<usize> {
        Err(io::Error::other(UndeclaredKey::new(key)))
    }
    fn visit(&self, _visit: &mut crate::engine::LiveRowVisitor<'_>) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "staged keyspace scan",
        ))
    }
    fn visit_stored_keys(&self, _visit: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "staged retained key scan",
        ))
    }
    fn command_time(&self) -> Instant {
        Instant::now()
    }
    fn list_pushed(&mut self, _index: usize) {}
    fn reclaim(&mut self, _index: usize) -> io::Result<bool> {
        Ok(false)
    }
    fn expired(&self, _index: usize) -> bool {
        false
    }
    fn entry(&self, index: usize) -> Option<EntryRef<'_, [u8]>>;
    fn set(&mut self, index: usize, change: Change<Vec<u8>>) -> io::Result<()>;
    #[cfg(not(feature = "search"))]
    fn delete_retained(&mut self, index: usize) -> io::Result<()> {
        self.set(index, Change::Delete)
    }
    fn byte_edit(&mut self, index: usize, edit: nazo_state::ByteEdit) -> io::Result<()> {
        let change = edit.into_change(self.entry(index))?;
        self.set(index, change)
    }
    fn put_object(
        &mut self,
        index: usize,
        value: Vec<u8>,
        expires_at: Option<Instant>,
        no_evict: bool,
    ) -> io::Result<()>;
    fn apply_edit(&mut self, index: usize, edit: nazo_state::TransactionEdit) -> io::Result<()> {
        use nazo_state::TransactionEdit;
        match edit {
            TransactionEdit::ContainerDelta(_) => {
                return Err(io::Error::other("container effect requires storage scope"));
            }
            TransactionEdit::Value(change) => self.set(index, change)?,
            TransactionEdit::Patch { patch, access } => {
                self.byte_edit(index, nazo_state::ByteEdit::Patch(patch))?;
                if !matches!(access, nazo_state::AccessMetadata::Preserve) {
                    self.set_access(index, access)?;
                }
            }
            TransactionEdit::Put {
                value,
                expires_at,
                no_evict,
                access,
            } => {
                self.put_object(index, value, expires_at, no_evict)?;
                if !matches!(access, nazo_state::AccessMetadata::Preserve) {
                    self.set_access(index, access)?;
                }
            }
            TransactionEdit::Metadata {
                expires_at,
                no_evict,
            } => self.metadata(index, expires_at, no_evict)?,
            TransactionEdit::Touch => self.touch(index)?,
            TransactionEdit::Expiration(at) => self.expire(index, at)?,
            TransactionEdit::Representation { value, expires_at } => {
                self.representation(index, value, expires_at)?;
            }
        }
        Ok(())
    }
    fn metadata(
        &mut self,
        index: usize,
        expires_at: Option<Instant>,
        no_evict: bool,
    ) -> io::Result<()>;
    fn touch(&mut self, index: usize) -> io::Result<()>;
    fn expire(&mut self, index: usize, at: Option<Instant>) -> io::Result<()>;
    fn representation(
        &mut self,
        index: usize,
        value: Vec<u8>,
        expires_at: Option<Instant>,
    ) -> io::Result<()>;
}

#[derive(Debug)]
pub(super) struct UndeclaredKey();
impl UndeclaredKey {
    fn new(key: &[u8]) -> Self {
        {
            let _ = key;
            Self()
        }
    }
}
impl std::fmt::Display for UndeclaredKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("undeclared transaction key")
    }
}
impl std::error::Error for UndeclaredKey {}

#[cfg(feature = "lua")]
pub(super) enum DeclaredKeys<'a> {
    Scoped {
        physical: &'a [&'a [u8]],
        logical: &'a [&'a [u8]],
    },
    Queued {
        args: crate::resp::Args<'a>,
        count: usize,
        database: Option<nazo_state::DatabaseId>,
    },
}

#[cfg(feature = "lua")]
impl DeclaredKeys<'_> {
    fn contains(&self, key: &[u8]) -> bool {
        match *self {
            Self::Scoped { physical: keys, .. } => keys.contains(&key),
            Self::Queued {
                args,
                count,
                database,
            } => {
                let logical = match database {
                    Some(database) => database.logical_key(key),
                    None => Some(key),
                };
                logical.is_some_and(|logical| {
                    args.tail(3).take(count).any(|declared| declared == logical)
                })
            }
        }
    }
    fn contains_transfer(&self, logical: &[u8]) -> bool {
        match *self {
            Self::Scoped { logical: keys, .. } => keys.contains(&logical),
            Self::Queued {
                args,
                count,
                database: Some(_),
            } => args.tail(3).take(count).any(|key| key == logical),
            _ => false,
        }
    }
}

/// A transaction may narrow its locked key domain and cap resource use.
/// The fixed-row case needs no second key list: the native row map already
/// owns admission. Only a broader queued/dynamic transaction needs a subset.
#[cfg(feature = "lua")]
pub(super) struct ScopePolicy<'a> {
    pub(super) declared: Option<DeclaredKeys<'a>>,
    pub(super) value_bytes: usize,
    pub(super) scan_work: usize,
    pub(super) database: u64,
}

#[cfg(feature = "lua")]
impl ScopePolicy<'_> {
    fn contains(&self, fixed: &[&[u8]], key: &[u8]) -> bool {
        self.declared.as_ref().map_or_else(
            || fixed.binary_search(&key).is_ok(),
            |keys| keys.contains(key),
        )
    }
}

/// An unrestricted transaction has no policy storage or runtime limit branch.
/// A bounded caller supplies a concrete policy to the same native implementation.
pub(super) trait ScopeAccess {
    #[cfg(feature = "lua")]
    fn limits(&self) -> Option<&ScopePolicy<'_>>;
}

impl ScopeAccess for () {
    #[cfg(feature = "lua")]
    #[inline(always)]
    fn limits(&self) -> Option<&ScopePolicy<'_>> {
        None
    }
}

#[cfg(feature = "lua")]
impl ScopeAccess for &ScopePolicy<'_> {
    #[inline(always)]
    fn limits(&self) -> Option<&ScopePolicy<'_>> {
        Some(self)
    }
}

pub(super) struct Staged<'a, B, P = ()> {
    set: Option<&'a dyn nazo_state::native::SetBackend>,
    memory: Option<&'a dyn nazo_state::MemoryIntrospection>,
    #[cfg(feature = "search")]
    search_cache: Option<&'a nazo_state::native::search::order::Cache>,
    // Fixed-key batches cannot edit catalog metadata. Dynamic scopes must
    // observe their current overlay instead of caching the initial hint.
    #[cfg(not(feature = "search"))]
    opaque_catalog: Option<bool>,
    publications: Option<&'a dyn crate::pubsub::Source>,
    keys: &'a [&'a [u8]],
    #[cfg_attr(not(feature = "lua"), allow(dead_code))]
    scope_policy: P,
    batch: RefCell<&'a mut B>,
    at: Instant,
    lazy_expiry: bool,
    cluster_mode: bool,
    array_config: nazo_state::native::ArrayConfig,
    stream_config: nazo_state::native::StreamConfig,
    bitmap_roaring: bool,
    bitmap_max_bytes: usize,
}

impl<'a, B: Rows> Staged<'a, B> {
    pub(super) fn new(keys: &'a [&'a [u8]], batch: &'a mut B) -> Self {
        Self {
            set: None,
            memory: None,
            #[cfg(feature = "search")]
            search_cache: None,
            #[cfg(not(feature = "search"))]
            opaque_catalog: (!batch.dynamic_keys()).then_some(false),
            publications: None,
            keys,
            scope_policy: (),
            at: batch.command_time(),
            batch: RefCell::new(batch),
            lazy_expiry: true,
            cluster_mode: false,
            array_config: Default::default(),
            stream_config: Default::default(),
            bitmap_roaring: false,
            bitmap_max_bytes: 512 * 1024 * 1024,
        }
    }

    #[cfg(feature = "lua")]
    pub(super) fn with_scope_policy(
        self,
        policy: &'a ScopePolicy<'a>,
    ) -> Staged<'a, B, &'a ScopePolicy<'a>> {
        Staged {
            set: self.set,
            memory: self.memory,
            #[cfg(feature = "search")]
            search_cache: self.search_cache,
            #[cfg(not(feature = "search"))]
            opaque_catalog: self.opaque_catalog,
            publications: self.publications,
            keys: self.keys,
            scope_policy: policy,
            batch: self.batch,
            at: self.at,
            lazy_expiry: self.lazy_expiry,
            cluster_mode: self.cluster_mode,
            array_config: self.array_config,
            stream_config: self.stream_config,
            bitmap_roaring: self.bitmap_roaring,
            bitmap_max_bytes: self.bitmap_max_bytes,
        }
    }
}

impl<'a, B: Rows, P: ScopeAccess> Staged<'a, B, P> {
    pub(super) fn with_set(mut self, set: Option<&'a dyn nazo_state::native::SetBackend>) -> Self {
        self.set = set;
        self
    }
    #[cfg(feature = "lua")]
    #[inline(always)]
    fn limits(&self) -> Option<&ScopePolicy<'_>> {
        self.scope_policy.limits()
    }

    pub(super) fn with_cluster_mode(mut self, enabled: bool) -> Self {
        self.cluster_mode = enabled;
        self
    }
    pub(super) fn with_memory_view(
        mut self,
        memory: Option<&'a dyn nazo_state::MemoryIntrospection>,
    ) -> Self {
        self.memory = memory;
        self
    }
    pub(super) fn with_index_state(mut self, db: &'a (impl Engine + ?Sized)) -> Self {
        #[cfg(feature = "search")]
        {
            self.search_cache = db.search_cache();
        }
        #[cfg(not(feature = "search"))]
        if let Some(present) = &mut self.opaque_catalog {
            *present = db.opaque_search_catalog();
        }
        self
    }
    pub(super) fn with_publications(mut self, pending: &'a dyn crate::pubsub::Source) -> Self {
        self.publications = Some(pending);
        self
    }
    pub(super) fn with_array_config(mut self, config: nazo_state::native::ArrayConfig) -> Self {
        self.array_config = config;
        self
    }
    pub(super) fn with_bitmap_max_bytes(mut self, limit: usize) -> Self {
        self.bitmap_max_bytes = limit;
        self
    }
    pub(super) fn with_bitmap_roaring(mut self, enabled: bool) -> Self {
        self.bitmap_roaring = enabled;
        self
    }
    pub(super) fn with_stream_config(mut self, config: nazo_state::native::StreamConfig) -> Self {
        self.stream_config = config;
        self
    }
    pub(super) fn with_lazy_expiry(mut self, enabled: bool) -> Self {
        self.lazy_expiry = enabled;
        self
    }

    #[inline]
    fn declared_key(&self, key: &[u8]) -> io::Result<()> {
        #[cfg(feature = "lua")]
        if self
            .limits()
            .and_then(|scope| scope.declared.as_ref())
            .is_some_and(|keys| !keys.contains(key))
        {
            return Err(io::Error::other(UndeclaredKey::new(key)));
        }
        let _ = key;
        Ok(())
    }

    /// Unbounded native operations retain the value budget, but only on
    /// rows they actually access. This peek does not observe or reclaim expiry.
    #[inline]
    fn public_key(&self, key: &[u8]) -> io::Result<()> {
        self.declared_key(key)?;
        self.bounded_key(key)
    }

    #[inline]
    fn bounded_key(&self, key: &[u8]) -> io::Result<()> {
        #[cfg(not(feature = "lua"))]
        let _ = key;
        #[cfg(feature = "lua")]
        if let Some(scope) = self.limits() {
            let rows = self.batch.borrow();
            let row = if rows.dynamic_keys() {
                rows.lookup(key)
            } else {
                let index = self
                    .keys
                    .binary_search(&key)
                    .map_err(|_| io::Error::other(UndeclaredKey::new(key)))?;
                rows.entry(index)
            };
            if row.is_some_and(|entry| entry.value.len() > scope.value_bytes) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "ERR script key exceeds the configured value limit",
                ));
            }
        }
        Ok(())
    }

    #[inline]
    fn public_keys(&self, keys: &[&[u8]]) -> io::Result<()> {
        #[cfg(feature = "lua")]
        if self.limits().is_some() {
            for &key in keys {
                self.public_key(key)?;
            }
        }
        let _ = keys;
        Ok(())
    }

    #[cfg(feature = "lua")]
    #[inline]
    fn public_value_len(&self, bytes: usize) -> io::Result<()> {
        if self.limits().is_some_and(|scope| bytes > scope.value_bytes) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR value exceeds budget",
            ));
        }
        Ok(())
    }

    #[inline]
    fn public_change(&self, change: &Change<Vec<u8>>) -> io::Result<()> {
        #[cfg(feature = "lua")]
        if let Change::Put { value, .. } = change {
            self.public_value_len(value.len())?;
        }
        let _ = change;
        Ok(())
    }

    #[inline]
    fn public_edits(&self, edits: &[nazo_state::TransactionEdit]) -> io::Result<()> {
        #[cfg(feature = "lua")]
        if self.limits().is_some() {
            for edit in edits {
                self.public_edit(edit)?;
            }
        }
        let _ = edits;
        Ok(())
    }

    #[cfg(feature = "lua")]
    #[inline]
    fn public_edit(&self, edit: &nazo_state::TransactionEdit) -> io::Result<()> {
        #[cfg(feature = "lua")]
        if self.limits().is_some() {
            use nazo_state::TransactionEdit;
            let bytes = match edit {
                TransactionEdit::Value(Change::Put { value, .. })
                | TransactionEdit::Put { value, .. }
                | TransactionEdit::Representation { value, .. } => value.len(),
                TransactionEdit::Patch { patch, .. } => patch.prepared_bytes(),
                TransactionEdit::ContainerDelta(delta) => delta.encoded_len_after(),
                _ => 0,
            };
            self.public_value_len(bytes)?;
        }
        let _ = edit;
        Ok(())
    }

    #[inline]
    fn public_access_index(&self, key: &[u8]) -> io::Result<usize> {
        self.public_key(key)?;
        self.access_index(key)
    }

    fn resolve_index(&self, key: &[u8]) -> io::Result<usize> {
        self.keys
            .binary_search(&key)
            .or_else(|_| self.batch.borrow_mut().resolve(key))
    }
    fn index(&self, key: &[u8]) -> io::Result<usize> {
        let index = self.resolve_index(key)?;
        if self.lazy_expiry && self.batch.borrow_mut().reclaim(index)? {
            #[cfg(feature = "replication")]
            self.record(key);
        }
        Ok(index)
    }
    fn track_access(&self, rows: &mut B, index: usize) -> io::Result<()> {
        if nazo_state::AccessNoTouch::is_active() {
            Ok(())
        } else {
            rows.track_access(index, self.memory)
        }
    }
    fn access_index(&self, key: &[u8]) -> io::Result<usize> {
        let index = self.index(key)?;
        self.track_access(&mut **self.batch.borrow_mut(), index)?;
        Ok(index)
    }

    fn projection_get<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<&[u8]>) -> R,
    ) -> io::Result<R> {
        let index = self.access_index(key)?;
        // Read the type at the point of access, after argument validation.
        // A resident set has no byte row, but is not a missing string.
        if self
            .set
            .and_then(|s| s.staged_set(key))
            .is_some_and(|(n, _)| n != 0)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                &crate::engine::WRONGTYPE[1..],
            ));
        }
        Ok(read(
            self.observe(self.batch.borrow().entry(index))
                .map(|e| e.value),
        ))
    }

    fn commit_raw<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        let indexes = keys
            .iter()
            .map(|key| self.index(key))
            .collect::<io::Result<Vec<_>>>()?;
        let (edits, result) = {
            {
                let mut rows = self.batch.borrow_mut();
                for &index in &indexes {
                    rows.track_access(index, self.memory)?;
                }
            }
            let batch = self.batch.borrow();
            let originals: Vec<_> = indexes
                .iter()
                .map(|&i| self.observe(batch.entry(i)))
                .collect();
            run(&originals)?
        };
        if indexes.len() != edits.len() {
            return Err(io::Error::other("wrong number of staged edits"));
        }
        let mut batch = self.batch.borrow_mut();
        for ((index, key), edit) in indexes.into_iter().zip(keys).zip(edits) {
            self.apply(&mut **batch, key, index, edit)?;
        }
        Ok(result)
    }

    fn routing_entry_raw<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        let batch = self.batch.borrow();
        let entry = if batch.dynamic_keys() {
            batch.lookup(key)
        } else {
            let index = self
                .keys
                .binary_search(&key)
                .map_err(|_| io::Error::other(UndeclaredKey::new(key)))?;
            batch.entry(index)
        };
        Ok(read(entry.filter(|entry| {
            crate::replay::replaying() || entry.expires_at.is_none_or(|deadline| deadline > at)
        })))
    }

    fn remove_many_raw<'key>(
        &self,
        keys: impl ExactSizeIterator<Item = &'key [u8]>,
    ) -> io::Result<usize> {
        #[cfg(not(feature = "search"))]
        let present = self.opaque_search_catalog();
        let mut indexes: smallvec::SmallVec<[_; 8]> = keys
            .map(|key| self.index(key).map(|index| (index, key)))
            .collect::<io::Result<_>>()?;
        indexes.sort_unstable_by_key(|&(index, _)| index);
        indexes.dedup_by_key(|pair| pair.0);
        let mut count = 0;
        let mut batch = self.batch.borrow_mut();
        #[cfg(not(feature = "search"))]
        for &(index, key) in &indexes {
            nazo_state::native::catalog::change(
                present,
                key,
                batch.entry(index),
                &Change::<Vec<u8>>::Delete,
            )?;
        }
        for (index, _key) in indexes {
            if let Some(view) = self.set.and_then(|s| s.staged_members(_key)) {
                if view.remove_key() {
                    count += 1;
                    #[cfg(feature = "replication")]
                    self.record(_key);
                }
                continue;
            }
            let changed = batch.entry(index).is_some();
            count += usize::from(changed);
            batch.set(index, Change::Delete)?;
            if changed {
                #[cfg(feature = "replication")]
                self.record(_key);
            }
        }
        Ok(count)
    }

    fn command_scope_raw<R>(
        &self,
        run: impl FnOnce(
            &dyn nazo_state::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, nazo_state::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        let (edits, result) = {
            let rows = self.batch.borrow();
            run(&StagedRead {
                rows: &**rows,
                keys: self.keys,
                at: self.at,
            })?
        };
        let keys: Vec<_> = edits.iter().map(|(key, _)| key.as_slice()).collect();
        let mut ordered = keys.clone();
        ordered.sort_unstable();
        if ordered.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "duplicate scoped key",
            ));
        }
        // Resolve every dynamic key before publishing any staged edit.
        let indexes = keys
            .iter()
            .map(|key| self.index(key))
            .collect::<io::Result<Vec<_>>>()?;
        let mut rows = self.batch.borrow_mut();
        for (index, (key, edit)) in indexes.into_iter().zip(edits) {
            self.apply(&mut **rows, &key, index, edit)?;
        }
        Ok(result)
    }

    fn observe<'b>(&self, entry: Option<EntryRef<'b, [u8]>>) -> Option<EntryRef<'b, [u8]>> {
        entry.map(|mut row| {
            if let Some(access) = row.access {
                row.access_word = access.observe();
            }
            row
        })
    }

    fn access_changed(&self, rows: &mut B, index: usize) -> io::Result<()> {
        let word = if let Some(row) = rows.entry(index) {
            if let Some(access) = row.access {
                access.modified();
                None
            } else if self.access_config().mode != nazo_state::AccessMode::Disabled {
                Some(nazo_state::AccessConfig::modified_word(row.access_word))
            } else {
                None
            }
        } else {
            None
        };
        if let Some(word) = word {
            rows.set_access(index, nazo_state::AccessMetadata::Word(word))?;
        }
        Ok(())
    }
    fn update_raw<R>(
        &self,
        key: &[u8],
        update: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        let index = self.public_access_index(key)?;
        let mut batch = self.batch.borrow_mut();
        let (change, result) = update(self.observe(batch.entry(index)));
        self.public_change(&change)?;
        let changed = !matches!(change, Change::Keep)
            && (!matches!(change, Change::Delete) || batch.entry(index).is_some());
        batch.set(index, change)?;
        if changed {
            self.access_changed(&mut **batch, index)?;
            #[cfg(feature = "replication")]
            self.record(key);
        }
        Ok(result)
    }

    #[cfg(feature = "replication")]
    fn record(&self, key: &[u8]) {
        if self.replication_active() {
            crate::replication::effects::written(key);
        }
    }

    fn apply(
        &self,
        rows: &mut B,
        _key: &[u8],
        index: usize,
        edit: nazo_state::TransactionEdit,
    ) -> io::Result<()> {
        use nazo_state::TransactionEdit;
        let changed = match &edit {
            TransactionEdit::Value(Change::Keep) | TransactionEdit::Representation { .. } => false,
            TransactionEdit::Value(Change::Put { .. }) | TransactionEdit::Put { .. } => true,
            TransactionEdit::Patch { patch, .. } => !patch.is_empty(),
            #[cfg(not(feature = "search"))]
            TransactionEdit::Value(Change::Delete)
                if nazo_state::native::catalog::search_metadata(_key) =>
            {
                rows.entry(index).is_some() || rows.observed_lookup(_key).1
            }
            _ => rows.entry(index).is_some(),
        };
        match edit {
            #[cfg(not(feature = "search"))]
            TransactionEdit::Value(Change::Delete)
                if nazo_state::native::catalog::search_metadata(_key) =>
            {
                rows.delete_retained(index)?;
            }
            edit => rows.apply_edit(index, edit)?,
        }
        if changed {
            self.access_changed(rows, index)?;
            #[cfg(feature = "replication")]
            self.record(_key);
        }
        Ok(())
    }
    fn indexed_transfer<R>(
        &self,
        kind: crate::transfer::Kind,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        let run = |rows: &[Option<EntryRef<'_, [u8]>>]| -> io::Result<_> {
            let (edits, result) = run(rows)?;
            self.public_edits(&edits)?;
            Ok((edits, result))
        };
        #[cfg(feature = "search")]
        {
            if !self.batch.borrow().dynamic_keys() {
                return self.commit_raw(keys, run);
            }
            use nazo_state::native::search::order::{BatchPlan, CATALOG};
            let plan = self.projection_get(CATALOG, |raw| {
                BatchPlan::from_catalog(raw, keys, self.search_indexing_options())
            })??;
            let Some(plan) = plan else {
                return self.commit_raw(keys, run);
            };
            let plan = match kind {
                crate::transfer::Kind::Move => plan.moving(),
                crate::transfer::Kind::Copy => plan.copying(),
                crate::transfer::Kind::Rename | crate::transfer::Kind::RenameNx => plan.renaming(),
            };
            self.commit_raw(&plan.keys(), |entries| {
                plan.apply(
                    entries,
                    crate::commands::Adapter::new(self).native_time_millis(),
                    &mut Some(run),
                )
            })
        }
        #[cfg(not(feature = "search"))]
        {
            let _ = kind;
            self.indexed_commit_without_search(keys, run)
        }
    }
    #[cfg(not(feature = "search"))]
    fn indexed_commit_without_search<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        let present = self.opaque_search_catalog();
        self.commit_raw(keys, |rows| {
            let (edits, result) = run(rows)?;
            nazo_state::native::catalog::batch(present, keys, rows, &edits)?;
            Ok((edits, result))
        })
    }
}

struct StagedRead<'a, B> {
    rows: &'a B,
    keys: &'a [&'a [u8]],
    at: Instant,
}
impl<B: Rows> nazo_state::TransactionRead for StagedRead<'_, B> {
    fn entry(&self, key: &[u8]) -> Option<EntryRef<'_, [u8]>> {
        if self.rows.dynamic_keys() {
            self.rows.lookup(key)
        } else {
            self.keys
                .binary_search(&key)
                .ok()
                .and_then(|index| self.rows.entry(index))
        }
    }
    #[cfg(not(feature = "search"))]
    fn observed_entry(&self, key: &[u8]) -> (Option<EntryRef<'_, [u8]>>, bool) {
        if self.rows.dynamic_keys() {
            self.rows.observed_lookup(key)
        } else {
            self.keys
                .binary_search(&key)
                .ok()
                .map_or((None, false), |index| {
                    (self.rows.entry(index), self.rows.expired(index))
                })
        }
    }
    fn command_time(&self) -> Instant {
        self.at
    }
    fn visit_stored_keys(
        &self,
        visitor: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.rows.visit_stored_keys(visitor)
    }
    fn visit(&self, visitor: &mut nazo_state::TransactionVisitor<'_>) -> io::Result<()> {
        self.rows.visit(&mut |key, _| {
            if let Some(entry) = self.entry(key) {
                visitor(key, entry)?;
            }
            Ok(())
        })
    }
}

/// A scoped operation may derive keys from declared data (SORT BY/GET).
/// Its business reads remain confined to the script; private index edits
/// are projected separately from the same transaction view.
#[cfg(feature = "lua")]
struct DeclaredRead<'a> {
    inner: &'a dyn nazo_state::TransactionRead,
    policy: &'a ScopePolicy<'a>,
    fixed: &'a [&'a [u8]],
    violation: std::cell::Cell<Option<io::Error>>,
}

#[cfg(feature = "lua")]
impl nazo_state::TransactionRead for DeclaredRead<'_> {
    fn entry(&self, key: &[u8]) -> Option<EntryRef<'_, [u8]>> {
        if !self.policy.contains(self.fixed, key) {
            self.violation
                .set(Some(io::Error::other(UndeclaredKey::new(key))));
            return None;
        }
        let row = self.inner.entry(key);
        if row.is_some_and(|entry| entry.value.len() > self.policy.value_bytes) {
            self.violation.set(Some(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR value exceeds budget",
            )));
            return None;
        }
        row
    }
    fn command_time(&self) -> Instant {
        self.inner.command_time()
    }
    fn visit_stored_keys(
        &self,
        _visitor: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "ERR script global key scan is not allowed",
        ))
    }
    fn visit(&self, _visitor: &mut nazo_state::TransactionVisitor<'_>) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "ERR script global key scan is not allowed",
        ))
    }
}

impl<B: Rows, P: ScopeAccess> Engine for Staged<'_, B, P> {
    fn set_backend(&self) -> Option<&dyn nazo_state::native::SetBackend> {
        self.set
    }
    fn memory_view(&self) -> Option<&dyn nazo_state::MemoryIntrospection> {
        self.memory
    }
    fn configure_access(&self, _: nazo_state::AccessConfig) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "access configuration during an atomic command",
        ))
    }
    fn reclaim_memory(&self) -> io::Result<()> {
        self.memory
            .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "memory reclamation"))?
            .defer_reclaim()
    }
    fn key_memory(&self, key: &[u8]) -> io::Result<Option<nazo_state::KeyMemory>> {
        self.public_key(key)?;
        let _peek = nazo_state::AccessNoTouch::enter();
        let index = self.index(key)?;
        Ok(self
            .batch
            .borrow()
            .entry(index)
            .map(|row| nazo_state::KeyMemory::from_entry(key, row, self.access_config())))
    }
    fn eviction_candidates(
        &self,
        cursor: u64,
        count: usize,
    ) -> io::Result<(u64, Vec<nazo_state::EvictionCandidate>)> {
        let _peek = nazo_state::AccessNoTouch::enter();
        let start = (cursor as usize).min(self.keys.len());
        let end = start
            .saturating_add(count.clamp(1, 1024))
            .min(self.keys.len());
        let mut candidates = Vec::new();
        for key in &self.keys[start..end] {
            if let Some(metadata) = self.key_memory(key)? {
                candidates.push(nazo_state::EvictionCandidate {
                    key: key.to_vec(),
                    metadata,
                });
            }
        }
        Ok((
            if end == self.keys.len() {
                0
            } else {
                end as u64
            },
            candidates,
        ))
    }

    #[cfg(not(feature = "search"))]
    fn opaque_search_catalog(&self) -> bool {
        if let Some(present) = self.opaque_catalog {
            return present;
        }
        let rows = self.batch.borrow();
        let (catalog, expired) = rows.observed_lookup(nazo_state::native::catalog::SEARCH);
        catalog.is_some() || expired
    }
    #[cfg(feature = "search")]
    fn search_cache(&self) -> Option<&nazo_state::native::search::order::Cache> {
        self.search_cache
    }
    #[cfg(feature = "replication")]
    fn replication_active(&self) -> bool {
        self.publications.is_some_and(|p| p.replication_active())
    }
    #[cfg(feature = "replication")]
    fn replicate_effect(&self, frame: Vec<u8>, keys: Vec<Vec<u8>>, owner: u64) {
        if let Some(pending) = self.publications {
            pending.effect(frame, keys, owner);
        }
    }
    #[cfg(feature = "replication")]
    fn replication_failed(&self) {
        if let Some(pending) = self.publications {
            pending.failed();
        }
    }
    fn pubsub(&self, shard: bool) -> Option<&nazo_state::pubsub::PubSub> {
        self.publications.map(|pending| pending.broker(shard))
    }
    fn publish(&self, channel: &[u8], payload: &[u8], shard: bool) -> io::Result<usize> {
        self.publications
            .map_or(Ok(0), |pending| pending.publish(channel, payload, shard))
    }

    #[cfg(feature = "lua")]
    fn replication_database(&self) -> u64 {
        self.limits().map_or(0, |policy| policy.database)
    }

    fn cluster_mode(&self) -> bool {
        self.cluster_mode
    }
    fn array_config(&self) -> nazo_state::native::ArrayConfig {
        self.array_config
    }
    fn bitmap_roaring(&self) -> bool {
        self.bitmap_roaring
    }
    fn bitmap_max_bytes(&self) -> usize {
        self.bitmap_max_bytes
    }
    fn stream_config(&self) -> nazo_state::native::StreamConfig {
        self.stream_config
    }
    fn transfer(
        &self,
        op: &crate::transfer::Transfer<'_>,
    ) -> io::Result<(crate::transfer::Outcome, bool)> {
        let cross = op.source.0 != op.destination.0;
        if !self.batch.borrow().dynamic_keys() {
            if cross {
                return Err(io::Error::other(UndeclaredKey::new(op.destination.1)));
            }
            return op.logical_keys(|keys| {
                let result = op.commit(self, keys)?;
                if result.1 {
                    self.list_pushed(op.destination.1);
                }
                Ok(result)
            });
        }
        op.physical_keys(|keys| {
            #[cfg(feature = "lua")]
            if cross && let Some(policy) = self.limits() {
                // A scoped transaction can qualify a declared logical key
                // in another database; only the dynamic row map can own it.
                if !policy.declared.as_ref().is_some_and(|declared| {
                    declared.contains_transfer(op.source.1)
                        && declared.contains_transfer(op.destination.1)
                }) {
                    return Err(io::Error::other(UndeclaredKey::new(op.destination.1)));
                }
                for key in keys {
                    self.bounded_key(key)?;
                }
                let result = self.indexed_transfer(op.kind, keys, |entries| {
                    op.stage(entries, self.command_time())
                })?;
                if result.1 {
                    let index = self.index(keys[keys.len() - 1])?;
                    self.batch.borrow_mut().list_pushed(index);
                }
                return Ok(result);
            }
            let result = op.commit(self, keys)?;
            if result.1 {
                self.list_pushed(keys[keys.len() - 1]);
            }
            Ok(result)
        })
    }

    fn indexed_move<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.public_keys(keys)?;
        self.indexed_transfer(crate::transfer::Kind::Move, keys, run)
    }
    fn indexed_rename<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.public_keys(keys)?;
        self.indexed_transfer(crate::transfer::Kind::Rename, keys, run)
    }
    fn indexed_copy<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.public_keys(keys)?;
        self.indexed_transfer(crate::transfer::Kind::Copy, keys, run)
    }
    fn command_scope<R>(
        &self,
        run: impl FnOnce(&dyn nazo_state::TransactionRead) -> io::Result<crate::engine::ScopeEdits<R>>,
    ) -> io::Result<R> {
        #[cfg(feature = "lua")]
        if self.limits().is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR script command requires declared-row transaction",
            ));
        }
        self.command_scope_raw(run)
    }
    #[cfg(feature = "search")]
    fn index_projection_scope<R>(
        &self,
        run: impl FnOnce(&dyn nazo_state::TransactionRead) -> io::Result<crate::engine::ScopeEdits<R>>,
    ) -> io::Result<R> {
        self.command_scope_raw(|read| {
            let (edits, result) = run(read)?;
            #[cfg(feature = "lua")]
            if self.limits().is_some() {
                // Projection metadata is internal, but a derived business-row
                // edit is subject to the same authority as any other edit.
                for (key, edit) in &edits {
                    if !nazo_state::native::catalog::search_metadata(key) {
                        self.public_key(key)?;
                        self.public_edit(edit)?;
                    }
                }
            }
            Ok((edits, result))
        })
    }

    #[cfg(feature = "lua")]
    fn indexed_scope<R>(
        &self,
        now_ms: u64,
        written_keys: &[&[u8]],
        run: impl FnOnce(&dyn nazo_state::TransactionRead) -> io::Result<crate::engine::ScopeEdits<R>>,
    ) -> io::Result<R> {
        self.public_keys(written_keys)?;
        self.command_scope_raw(|read| {
            let (changes, result) = if let Some(policy) = self.limits() {
                let scoped = DeclaredRead {
                    inner: read,
                    policy,
                    fixed: self.keys,
                    violation: std::cell::Cell::new(None),
                };
                let evaluated = run(&scoped);
                if let Some(error) = scoped.violation.take() {
                    return Err(error);
                }
                let (changes, result) = evaluated?;
                for (key, edit) in &changes {
                    if !policy.contains(self.keys, key) {
                        return Err(io::Error::other(UndeclaredKey::new(key)));
                    }
                    self.public_edit(edit)?;
                }
                (changes, result)
            } else {
                run(read)?
            };
            #[cfg(feature = "search")]
            let changes = nazo_state::native::search::order::scope_changes(
                read,
                changes,
                now_ms,
                written_keys,
                self.search_indexing_options(),
            )?;
            #[cfg(not(feature = "search"))]
            {
                let _ = now_ms;
                nazo_state::native::catalog::scope(read, &changes)?;
            }
            Ok((changes, result))
        })
    }

    fn indexed_commit<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        // Validate public rows before the index planner introduces private postings.
        self.public_keys(keys)?;
        let run = |rows: &[Option<EntryRef<'_, [u8]>>]| -> io::Result<_> {
            let (edits, result) = run(rows)?;
            self.public_edits(&edits)?;
            Ok((edits, result))
        };
        #[cfg(feature = "search")]
        {
            if !self.batch.borrow().dynamic_keys() {
                return self.commit_raw(keys, run);
            }
            use nazo_state::native::search::order::{BatchPlan, CATALOG};
            let plan = self.projection_get(CATALOG, |raw| {
                BatchPlan::from_catalog(raw, keys, self.search_indexing_options())
            })??;
            let Some(plan) = plan else {
                return self.commit_raw(keys, run);
            };
            self.commit_raw(&plan.keys(), |entries| {
                plan.apply(
                    entries,
                    crate::commands::Adapter::new(self).native_time_millis(),
                    &mut Some(run),
                )
            })
        }
        #[cfg(not(feature = "search"))]
        {
            self.indexed_commit_without_search(keys, run)
        }
    }
    fn lazy_expiry_enabled(&self) -> bool {
        self.lazy_expiry
    }
    fn indexed_update<R>(
        &self,
        key: &[u8],
        intent: nazo_state::native::WriteIntent<'_>,
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.public_key(key)?;
        #[cfg(feature = "search")]
        {
            if !self.batch.borrow().dynamic_keys() {
                return self.update_raw(key, edit);
            }
            use nazo_state::native::search::order::{CATALOG, Plan};
            let plan = self.projection_get(CATALOG, |raw| {
                Plan::from_catalog(raw, key, self.search_indexing_options())
            })??;
            let Some(plan) = plan else {
                return self.update_raw(key, edit);
            };
            self.commit_raw(&plan.keys(), |entries| {
                let mut failure = None;
                let edit = |entry: Option<EntryRef<'_, [u8]>>| {
                    let (change, result) = edit(entry);
                    if let Err(error) = self.public_change(&change) {
                        failure = Some(error);
                        (Change::Keep, result)
                    } else {
                        (change, result)
                    }
                };
                let projected = plan.apply(
                    entries,
                    intent,
                    crate::commands::Adapter::new(self).native_time_millis(),
                    &mut Some(edit),
                )?;
                match failure {
                    Some(error) => Err(error),
                    None => Ok(projected),
                }
            })
        }
        #[cfg(not(feature = "search"))]
        {
            let _ = intent;
            let present = self.opaque_search_catalog();
            self.update_raw(key, |row| {
                let (change, result) = edit(row);
                match nazo_state::native::catalog::change(present, key, row, &change) {
                    Ok(()) => (change, Ok(result)),
                    Err(error) => (Change::Keep, Err(error)),
                }
            })?
        }
    }
    const STAGED: bool = true;
    const ATOMIC_COMMANDS: bool = true;
    fn visit_live_rows(&self, visit: &mut crate::engine::LiveRowVisitor<'_>) -> io::Result<()> {
        self.batch.borrow().visit(visit)
    }
    #[cfg(feature = "search")]
    fn index_snapshot(
        &self,
        previous: &[nazo_state::native::search::ShardStamp],
        visit: &mut nazo_state::native::search::ShardVisit<'_>,
    ) -> io::Result<Vec<nazo_state::native::search::ShardStamp>> {
        use nazo_state::native::search::{IndexDocument, ShardStamp};
        // The global command scope already protects this merged original/staged
        // view. Emit all formerly known shard ids so deleted old documents are
        // retired, then publish this temporary snapshot as one logical shard.
        for shard in 0..previous.len().max(1) {
            visit(shard, None)?;
        }
        let now = crate::commands::Adapter::new(self).native_time_millis();
        let rows = self.batch.borrow();
        #[cfg(feature = "lua")]
        let mut remaining = self
            .limits()
            .map(|scope| (scope.scan_work, scope.value_bytes));
        rows.visit(&mut |key, value| {
            #[cfg(feature = "lua")]
            if let Some((work, bytes)) = &mut remaining {
                // The refresh visits every row in the private view; account
                // actual work before decoding index postings or hash deadlines.
                // Unrelated scalar values are not read for this purpose.
                let inspected = if nazo_state::native::catalog::search_metadata(key)
                    || nazo_state::native::value_type(value).ok() == Some("hash")
                {
                    value.len()
                } else {
                    0
                };
                let weight = key.len().saturating_add(inspected).saturating_add(16);
                if let (Some(next_work), Some(next_bytes)) =
                    (work.checked_sub(1), bytes.checked_sub(weight))
                {
                    *work = next_work;
                    *bytes = next_bytes;
                } else {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "ERR script search snapshot exceeds work budget",
                    ));
                }
            }
            let deadline = if rows.dynamic_keys() {
                rows.lookup(key).and_then(|row| row.expires_at)
            } else {
                self.keys
                    .binary_search(&key)
                    .ok()
                    .and_then(|index| rows.entry(index))
                    .and_then(|row| row.expires_at)
            };
            visit(
                0,
                Some(IndexDocument {
                    key,
                    value,
                    deadline,
                    field_deadline: nazo_state::native::hash_field_deadline(value, now)?,
                }),
            )?;
            Ok(())
        })?;
        Ok(vec![ShardStamp::uncached()])
    }
    fn scan_keys(
        &self,
        _id: u64,
        cursor: u64,
        count: usize,
        mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        let mut position = 0_u64;
        let mut accepted = 0_usize;
        let mut next = None;
        #[derive(Debug)]
        struct ScanDone;
        impl std::fmt::Display for ScanDone {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("scan page complete")
            }
        }
        impl std::error::Error for ScanDone {}
        let result = self.batch.borrow().visit(&mut |key, value| {
            // The first subsequent row proves a nonzero continuation.
            // Do not traverse the remaining snapshot just to count it.
            if next.is_some() {
                return Err(io::Error::other(ScanDone));
            }
            #[cfg(feature = "lua")]
            if self
                .limits()
                .is_some_and(|scope| position >= scope.scan_work as u64)
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "ERR script keyspace scan exceeds work budget",
                ));
            }
            if position >= cursor {
                accepted += 1;
                if !visit(key, value)? || accepted >= count.max(1) {
                    next = Some(position + 1);
                }
            }
            position += 1;
            Ok(())
        });
        match result {
            Ok(()) => Ok(0),
            Err(error) if error.get_ref().is_some_and(|cause| cause.is::<ScanDone>()) => {
                Ok(next.expect("scan continuation"))
            }
            Err(error) => Err(error),
        }
    }
    fn commit_commands<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.public_keys(keys)?;
        self.commit_raw(keys, |rows| {
            let (edits, result) = run(rows)?;
            self.public_edits(&edits)?;
            Ok((edits, result))
        })
    }

    fn commit_lookup<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            &dyn Fn(usize) -> bool,
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.public_keys(keys)?;
        let indexes = keys
            .iter()
            .map(|key| self.resolve_index(key))
            .collect::<io::Result<Vec<_>>>()?;
        let (edits, result) = {
            {
                let mut rows = self.batch.borrow_mut();
                for &index in &indexes {
                    rows.track_access(index, self.memory)?;
                }
            }
            let rows = self.batch.borrow();
            let originals: Vec<_> = indexes.iter().map(|&index| rows.entry(index)).collect();
            run(&originals, &|index| {
                self.lazy_expiry && rows.expired(indexes[index])
            })?
        };
        if indexes.len() != edits.len() {
            return Err(io::Error::other("wrong number of staged edits"));
        }
        self.public_edits(&edits)?;
        let mut rows = self.batch.borrow_mut();
        for ((index, key), edit) in indexes.into_iter().zip(keys).zip(edits) {
            if !matches!(edit, nazo_state::TransactionEdit::Value(Change::Keep))
                && self.lazy_expiry
                && rows.reclaim(index)?
            {
                #[cfg(feature = "replication")]
                self.record(key);
            }
            self.apply(&mut **rows, key, index, edit)?;
        }
        Ok(result)
    }

    fn command_time(&self) -> Instant {
        self.at
    }

    fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        self.declared_key(key)?;
        let _peek = nazo_state::AccessNoTouch::enter();
        if let Some((count, deadline)) = self.set.and_then(|s| s.staged_set(key)) {
            return Ok((count != 0).then_some(deadline));
        }
        let index = self.access_index(key)?;
        Ok(self
            .observe(self.batch.borrow().entry(index))
            .map(|row| row.expires_at))
    }
    fn contains_key(&self, key: &[u8]) -> io::Result<bool> {
        self.declared_key(key)?;
        if let Some((count, _)) = self.set.and_then(|s| s.staged_set(key)) {
            return Ok(count != 0);
        }
        self.projection_get(key, |v| v.is_some())
    }
    fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<std::time::Duration>>> {
        let Some(deadline) = self.expiration(key)? else {
            return Ok(None);
        };
        let Some(deadline) = deadline else {
            return Ok(Some(None));
        };
        // Redis subtracts two epoch-millisecond counters. Rounding the
        // duration after subtraction would lose one millisecond inside EXEC.
        let millis = |at| {
            crate::engine::clock()
                .sample_at(at)
                .and_then(|(wall, _)| wall.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|d| u64::try_from(d.as_millis()).ok())
                .ok_or_else(|| io::Error::other("deadline outside epoch milliseconds"))
        };
        let remaining =
            millis(deadline)?.saturating_sub(millis(self.batch.borrow().command_time())?);
        Ok(Some(Some(std::time::Duration::from_millis(remaining))))
    }

    fn list_pushed(&self, key: &[u8]) {
        if self.public_key(key).is_err() {
            return;
        }
        let index = self.index(key).expect("list push requires a declared key");
        self.batch.borrow_mut().list_pushed(index);
    }

    fn get<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.public_key(key)?;
        self.projection_get(key, read)
    }
    fn get_projected<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.declared_key(key)?;
        self.projection_get(key, read)
    }
    #[cfg(feature = "search")]
    fn index_projection_get<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<&[u8]>) -> R,
    ) -> io::Result<R> {
        self.projection_get(key, read)
    }
    fn entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        let index = self.public_access_index(key)?;
        Ok(read(self.observe(self.batch.borrow().entry(index))))
    }
    fn routing_entry<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.public_key(key)?;
        self.routing_entry_raw(key, at, read)
    }
    #[cfg(feature = "replication")]
    fn replication_entry<R>(
        &self,
        physical: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.routing_entry_raw(physical, self.command_time(), read)
    }

    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.public_keys(keys)?;
        let indexes: smallvec::SmallVec<[_; 8]> = keys
            .iter()
            .map(|key| self.access_index(key))
            .collect::<io::Result<_>>()?;
        let batch = self.batch.borrow();
        let values: smallvec::SmallVec<[_; 8]> = indexes
            .iter()
            .zip(keys)
            .map(|(&index, key)| {
                if self.set.and_then(|s| s.staged_set(key)).is_some() {
                    // MGET returns nil for a present non-string and records its access.
                    None
                } else {
                    self.observe(batch.entry(index)).map(|entry| entry.value)
                }
            })
            .collect();
        Ok(read(&values))
    }

    fn byte_edit<R>(
        &self,
        key: &[u8],
        intent: nazo_state::native::WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(nazo_state::ByteEdit, R)>,
    ) -> io::Result<R> {
        self.public_key(key)?;
        #[cfg(feature = "search")]
        {
            let needs_index = {
                let rows = self.batch.borrow();
                rows.dynamic_keys() && !intent.non_document(rows.lookup(key))
            };
            if needs_index {
                use nazo_state::native::search::order::{CATALOG, Plan};
                if self
                    .projection_get(CATALOG, |raw| {
                        Plan::from_catalog(raw, key, self.search_indexing_options())
                    })??
                    .is_some()
                {
                    return self.indexed_update(key, intent, |entry| {
                        match prepare(entry)
                            .and_then(|(edit, result)| Ok((edit.into_change(entry)?, result)))
                        {
                            Ok((change, result)) => (change, Ok(result)),
                            Err(error) => (Change::Keep, Err(error)),
                        }
                    })?;
                }
            }
        }
        #[cfg(not(feature = "search"))]
        let present = self.opaque_search_catalog();
        #[cfg(not(feature = "search"))]
        let _ = intent;
        let index = self.access_index(key)?;
        let mut rows = self.batch.borrow_mut();
        let row = self.observe(rows.entry(index));
        let (edit, result) = prepare(row)?;
        #[cfg(feature = "lua")]
        if self.limits().is_some() {
            match &edit {
                nazo_state::ByteEdit::Value(change) => self.public_change(change)?,
                nazo_state::ByteEdit::Patch(patch) => {
                    self.public_value_len(patch.prepared_bytes())?
                }
            }
        }
        #[cfg(not(feature = "search"))]
        nazo_state::native::catalog::bytes(present, key, row, &edit)?;
        let changed = match &edit {
            nazo_state::ByteEdit::Value(Change::Keep) => false,
            nazo_state::ByteEdit::Value(Change::Delete) => rows.entry(index).is_some(),
            nazo_state::ByteEdit::Value(Change::Put { .. }) => true,
            nazo_state::ByteEdit::Patch(patch) => !patch.is_empty(),
        };
        rows.byte_edit(index, edit)?;
        if changed {
            self.access_changed(&mut **rows, index)?;
            #[cfg(feature = "replication")]
            self.record(key);
        }
        Ok(result)
    }
    fn update<R>(
        &self,
        key: &[u8],
        update: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.indexed_update(key, nazo_state::native::WriteIntent::All, update)
    }

    fn put(&self, key: &[u8], value: &[u8], expires_at: Option<Instant>) -> io::Result<()> {
        self.update(key, |_| {
            (
                Change::Put {
                    value: value.to_vec(),
                    expires_at,
                },
                (),
            )
        })?;
        // Transfer metadata at the type change, never after a later DEL.
        if let Some(view) = self.set.and_then(|s| s.staged_members(key)) {
            let (word, protected) = view.replace_with_bytes();
            let index = self.index(key)?;
            let mut rows = self.batch.borrow_mut();
            if protected {
                rows.metadata(index, expires_at, true)?;
            }
            if let Some(word) = word {
                rows.set_access(index, nazo_state::AccessMetadata::Word(word))?;
            }
        }
        Ok(())
    }

    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        self.public_key(key)?;
        if let Some(view) = self.set.and_then(|s| s.staged_members(key)) {
            let removed = view.remove_key();
            #[cfg(feature = "replication")]
            if removed {
                self.record(key);
            }
            return Ok(removed);
        }
        // The existing single-key DEL records a tombstone even on a miss.
        self.update(key, |entry| {
            (
                if entry.is_some() {
                    Change::Delete
                } else {
                    Change::Keep
                },
                entry.is_some(),
            )
        })
    }

    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        #[cfg(feature = "lua")]
        if self.limits().is_some() {
            for (key, value) in entries {
                self.public_key(key)?;
                self.public_value_len(value.len())?;
            }
        }
        #[cfg(not(feature = "search"))]
        let present = self.opaque_search_catalog();
        let indexes: smallvec::SmallVec<[_; 8]> = entries
            .iter()
            .map(|(key, _)| self.index(key))
            .collect::<io::Result<_>>()?;
        let mut batch = self.batch.borrow_mut();
        #[cfg(not(feature = "search"))]
        for (&index, (key, value)) in indexes.iter().zip(entries) {
            nazo_state::native::catalog::change(
                present,
                key,
                batch.entry(index),
                &Change::set(*value),
            )?;
        }
        for (index, (_key, value)) in indexes.into_iter().zip(entries) {
            self.track_access(&mut **batch, index)?;
            self.observe(batch.entry(index));
            batch.set(index, Change::set(value.to_vec()))?;
            self.access_changed(&mut **batch, index)?;
            #[cfg(feature = "replication")]
            self.record(_key);
        }
        Ok(())
    }

    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        #[cfg(feature = "lua")]
        if self.limits().is_some() {
            let keys: smallvec::SmallVec<[_; 8]> = keys.collect();
            self.public_keys(&keys)?;
            return self.remove_many_raw(keys.into_iter());
        }
        self.remove_many_raw(keys)
    }

    fn expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.expire_if(key, at, |_| true)
    }

    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        self.public_key(key)?;
        let mut accept = Some(accept);
        if let Some(set) = self.set
            && let Some(changed) =
                set.change_staged_deadline(key, at, &mut |old| accept.take().unwrap()(old))
        {
            #[cfg(feature = "replication")]
            if changed {
                self.record(key);
            }
            return Ok(changed);
        }
        let accept = accept.unwrap();
        let index = self.access_index(key)?;
        let mut batch = self.batch.borrow_mut();
        if self
            .observe(batch.entry(index))
            .is_some_and(|e| accept(e.expires_at))
        {
            batch.expire(index, at)?;
            self.access_changed(&mut **batch, index)?;
            #[cfg(feature = "replication")]
            self.record(key);
            return Ok(true);
        }
        Ok(false)
    }

    fn getex(
        &self,
        key: &[u8],
        at: Option<Instant>,
        out: &mut Vec<u8>,
        reply: impl FnOnce(&mut Vec<u8>, Option<&[u8]>) -> bool,
    ) -> io::Result<()> {
        let index = self.public_access_index(key)?;
        let mut batch = self.batch.borrow_mut();
        let entry = self.observe(batch.entry(index));
        if reply(out, entry.map(|e| e.value))
            && entry.is_some_and(|e| at.is_some() || e.expires_at.is_some())
        {
            batch.expire(index, at)?;
            self.access_changed(&mut **batch, index)?;
            #[cfg(feature = "replication")]
            self.record(key);
        }
        Ok(())
    }

    fn sweep(&self) -> io::Result<()> {
        Err(io::Error::other("maintenance in ordered batch"))
    }
}

#[cfg(all(test, feature = "lua"))]
#[path = "../tests/unit/pipeline_scope.rs"]
mod tests;
