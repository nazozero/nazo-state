//! Document identifiers belong to an index and commit with the source mutation.
//! Small reserved keys keep the metadata outside every logical database. Hash
//! collisions share a bucket whose records retain their complete identities.
use super::{DocumentKind, IndexingOptions, Schema, projection, wall_millis};
use crate::native::{NativeBackend, WriteIntent as Intent};
use crate::{Change, DatabaseId, EntryRef, TransactionEdit, TransactionRead};
use arc_swap::ArcSwapOption;
use serde::Deserialize;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
};

pub use crate::native::catalog::SEARCH as CATALOG;
const DOCUMENT: &[u8] = b"\xffFD";
const COUNTER: &[u8] = b"\xffFC";
// A reference posting can derive the ordinary display name from its physical key.
const SOURCE_NAME: u32 = u32::MAX;
const FORMAT: &[u8] = b"FO\x02";
const INVALID: u8 = 1;
const CATALOG_PRESENT: u8 = 2;

#[derive(Debug)]
pub(crate) struct IndexedMutation;
impl std::fmt::Display for IndexedMutation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("indexed mutation requires its metadata transaction")
    }
}
impl std::error::Error for IndexedMutation {}

/// Called with every source guard held, before a raw batch appends or publishes.
pub(crate) fn admit_unindexed<'a>(
    cache: &Cache,
    keys: impl IntoIterator<Item = &'a [u8]>,
) -> io::Result<()> {
    if cache.generation() != 0 && keys.into_iter().any(|key| cache.matches(key)) {
        return Err(io::Error::new(io::ErrorKind::WouldBlock, IndexedMutation));
    }
    Ok(())
}
pub(crate) fn deferred(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.is::<IndexedMutation>())
}

pub fn replace_many<B: NativeBackend + ?Sized>(
    backend: &B,
    pairs: &[(&[u8], &[u8])],
) -> io::Result<()> {
    let mut positions = BTreeMap::new();
    let mut unique = Vec::new();
    for &(key, value) in pairs {
        let slot = *positions.entry(key).or_insert_with(|| {
            unique.push((key, value));
            unique.len() - 1
        });
        unique[slot].1 = value;
    }
    replace_unique(backend, &unique)
}

pub(crate) fn replace_unique<B: NativeBackend + ?Sized>(
    backend: &B,
    unique: &[(&[u8], &[u8])],
) -> io::Result<()> {
    let keys: Vec<_> = unique.iter().map(|(key, _)| *key).collect();
    transaction(backend, &keys, |_| {
        Ok((
            unique
                .iter()
                .map(|(_, value)| Change::set(value.to_vec()).into())
                .collect(),
            (),
        ))
    })
}

pub fn remove_many<B: NativeBackend + ?Sized>(backend: &B, keys: &[&[u8]]) -> io::Result<usize> {
    transaction(
        backend,
        &crate::native::unique_remove_keys(keys),
        crate::native::remove_edits,
    )
}

pub fn flush_changes(read: &dyn TransactionRead) -> io::Result<Vec<(Vec<u8>, TransactionEdit)>> {
    let mut changes = Vec::new();
    read.visit_live_types(&mut |key, _| {
        if crate::native::catalog::search_metadata(key) {
            changes.push((key.to_vec(), Change::Delete.into()));
        }
        Ok(())
    })?;
    Ok(changes)
}

pub(crate) fn document_key(key: &[u8]) -> bool {
    key.len() == 8 && key.starts_with(DOCUMENT)
}

/// Persisted catalog order. Core indexing can skip aliases and dictionaries
/// without allocating them, while catalog owners deserialize the complete image.
#[derive(Default, Deserialize, serde::Serialize)]
pub struct Stored<A = Vec<(Vec<u8>, Vec<u8>)>, D = Vec<(Vec<u8>, BTreeSet<Vec<u8>>)>>(
    pub Vec<(Vec<u8>, Schema)>,
    pub A,
    pub D,
    pub u64,
);

impl Stored {
    pub fn decode(raw: Option<&[u8]>) -> io::Result<Self> {
        raw.map(serde_json::from_slice)
            .transpose()
            .map(Option::unwrap_or_default)
            .map_err(io::Error::other)
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        serde_json::to_vec(self).map_err(io::Error::other)
    }
}

struct Registry {
    image: Vec<u8>,
    indices: Vec<(Vec<u8>, Schema)>,
    epoch: u64,
    generation: u64,
}

fn key_position(keys: &[Vec<u8>], key: &[u8]) -> usize {
    keys.binary_search_by(|stored| stored.as_slice().cmp(key))
        .unwrap()
}

impl Registry {
    fn current(&self, raw: Option<&[u8]>) -> bool {
        raw == Some(self.image.as_slice())
    }

    fn check_catalog(
        &self,
        keys: &[Vec<u8>],
        rows: &[Option<EntryRef<'_, [u8]>>],
    ) -> io::Result<()> {
        if !self.current(rows[key_position(keys, CATALOG)].map(|e| e.value)) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        Ok(())
    }

    fn append_buckets(&self, source: &[u8], keys: &mut Vec<Vec<u8>>) {
        let logical = logical_key(source).unwrap();
        for (name, schema) in &self.indices {
            keys.push(bucket(DOCUMENT, name, source).to_vec());
            if matches_prefix(schema, logical) {
                keys.push(bucket(COUNTER, name, b"").to_vec());
            }
        }
    }
    fn parse(raw: &[u8], generation: u64) -> io::Result<Self> {
        let Stored(indices, _, _, epoch): Stored<serde::de::IgnoredAny, serde::de::IgnoredAny> =
            serde_json::from_slice(raw).map_err(io::Error::other)?;
        Ok(Self {
            image: raw.to_vec(),
            epoch,
            indices,
            generation,
        })
    }

    fn accepts(&self, key: &[u8]) -> bool {
        !self.indices.is_empty() && logical_key(key).is_some()
    }
    fn matches(&self, key: &[u8]) -> bool {
        logical_key(key).is_some_and(|key| {
            self.indices
                .iter()
                .any(|(_, schema)| matches_prefix(schema, key))
        })
    }
}

/// Ordinary native writes retain their single-key path. Prefix checks borrow
/// the immutable schema list without acquiring a store lock.
#[derive(Default)]
pub struct Cache {
    pub(super) totals: Arc<crate::byte_memory::Totals>,
    // Reading an ordinary key must not instantiate the catalog. Once published,
    // keep this state even after DROP so generation checks remain monotonic.
    state: OnceLock<Box<CatalogState>>,
}

#[derive(Default)]
struct CatalogState {
    epochs: OnceLock<Arc<[AtomicU64]>>,
    indexing: AtomicU64,
    generation: AtomicU64,
    registry: ArcSwapOption<Registry>,
    // Presence cannot be inferred from parsed metadata: a malformed catalog
    // still owns its documents, while an orphan malformed FD bucket does not.
    // Keep both facts in the existing one-byte atomic so readers never combine
    // two different catalog generations when testing physical ownership.
    status: AtomicU8,
    moved: ArcSwapOption<BTreeSet<Vec<u8>>>,
    moved_buckets: Mutex<BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>>,
}

impl Cache {
    pub(crate) fn new(totals: Arc<crate::byte_memory::Totals>) -> Self {
        Self {
            totals,
            state: OnceLock::new(),
        }
    }

    /// Use the store's current maxmemory for derived indexes. Zero is unlimited.
    pub fn set_memory_limit(&self, limit: usize) {
        self.totals.search_limit.store(limit, Ordering::Release);
    }

    pub(crate) fn shard_epochs(&self, count: usize) -> &Arc<[AtomicU64]> {
        self.state
            .get_or_init(Box::default)
            .epochs
            .get_or_init(|| (0..count).map(|_| AtomicU64::new(0)).collect())
    }

    pub(super) fn current(&self, stamps: &[super::ShardStamp]) -> bool {
        let Some(epochs) = self.state.get().and_then(|state| state.epochs.get()) else {
            return false;
        };
        // All counters advance under their shard's exclusive guard. If they
        // still match the last atomic cut, it was current at the first load.
        let now = crate::time::Instant::now();
        epochs.len() == stamps.len()
            && epochs.iter().zip(stamps).all(|(epoch, stamp)| {
                stamp.epoch != 0
                    && epoch.load(Ordering::Acquire) == stamp.epoch
                    && stamp.deadline.is_none_or(|deadline| deadline > now)
            })
    }

    pub fn indexing_options(&self) -> IndexingOptions {
        let Some(state) = self.state.get() else {
            return IndexingOptions::default();
        };
        let value = state.indexing.load(Ordering::Acquire);
        if value == 0 {
            IndexingOptions::default()
        } else {
            IndexingOptions {
                min_stem: value as u32,
                min_phonetic: (value >> 32) as u32,
            }
        }
    }

    pub fn set_indexing_options(&self, options: IndexingOptions) -> io::Result<()> {
        if !options.valid() {
            return Err(super::invalid("ERR invalid minimum stem length"));
        }
        self.state.get_or_init(Box::default).indexing.store(
            u64::from(options.min_stem) | (u64::from(options.min_phonetic) << 32),
            Ordering::Release,
        );
        Ok(())
    }

    pub(crate) fn publish(&self, raw: Option<&[u8]>) {
        let state = self.state.get_or_init(Box::default);
        let generation = state
            .generation
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        // A malformed catalog stays on the slow path, where decoding returns
        // an error before any source mutation or journal append.
        let parsed = raw.map(|raw| Registry::parse(raw, generation)).transpose();
        let mut status = 0;
        if raw.is_some() {
            status |= CATALOG_PRESENT;
        }
        if parsed.is_err() {
            status |= INVALID;
        }
        state.status.store(status, Ordering::Release);
        let registry = parsed.ok().flatten().map(Arc::new);
        if raw.is_none() {
            state
                .moved_buckets
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clear();
            state.moved.store(None);
        }
        state.registry.store(registry);
    }

    /// Remember bindings whose physical logical name differs from their display
    /// name. This covers moves outside an index prefix without consulting a
    /// catalog that may be published later in the same atomic frame.
    pub(crate) fn note_metadata(&self, key: &[u8], raw: Option<&[u8]>) {
        if !document_key(key) {
            return;
        }
        let state = self.state.get_or_init(Box::default);
        let mut moved = BTreeSet::new();
        if let Some(raw) = raw
            && decode(raw, |_, view| {
                // A posting can be published before its catalog in the same
                // frame. The binding itself records whether its displayed key
                // differs; no old schema or another index's prefix can hide it.
                if logical_key(view.source) != Some(view.display) {
                    moved.insert(view.source.to_vec());
                }
                Ok(())
            })
            .is_err()
        {
            // FD writers own their bucket guard, not the FT guard. Preserve
            // concurrent catalog publication's presence bit while retaining
            // the existing conservative parse-error flag.
            state.status.fetch_or(INVALID, Ordering::Release);
            return;
        }
        if moved.is_empty() && state.moved.load().is_none() {
            return;
        }
        let mut buckets = state
            .moved_buckets
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if buckets.get(key).is_some_and(|old| *old == moved)
            || moved.is_empty() && !buckets.contains_key(key)
        {
            return;
        }
        if moved.is_empty() {
            buckets.remove(key);
        } else {
            buckets.insert(key.to_vec(), moved);
        }
        let all: BTreeSet<_> = buckets
            .values()
            .flat_map(|keys| keys.iter().cloned())
            .collect();
        state.moved.store((!all.is_empty()).then(|| Arc::new(all)));
    }

    /// Presence is also available to consumers that compile no query commands
    /// while another dependency enables the core Search feature.
    pub(crate) fn has_catalog(&self) -> bool {
        self.state
            .get()
            .is_some_and(|state| state.status.load(Ordering::Acquire) & CATALOG_PRESENT != 0)
    }

    pub fn generation(&self) -> u64 {
        self.state
            .get()
            .map_or(0, |state| state.generation.load(Ordering::Acquire))
    }

    /// The catalog records index and flush identities in the same atomic frame
    /// as schema edits. Final-image publication cannot erase DROP/CREATE events.
    pub fn instance(&self, name: &[u8]) -> Option<(u64, u64)> {
        let registry = self.state.get()?.registry.load();
        let registry = registry.as_ref()?;
        let (_, schema) = registry.indices.iter().find(|(index, _)| index == name)?;
        Some((schema.incarnation, registry.epoch))
    }

    pub(crate) fn requires_index(&self, generation: u64, key: &[u8]) -> bool {
        self.generation() != generation || (generation != 0 && self.matches(key))
    }
    pub fn matches(&self, key: &[u8]) -> bool {
        self.requires_plan(key, true)
    }

    // A Set-to-Set edit cannot enter or leave the HASH/JSON projection.
    // Invalid catalogs, generation races and moved bindings still require
    // the ordinary indexing plan, even outside the configured prefixes.
    pub(crate) fn requires_plan(&self, key: &[u8], check_prefix: bool) -> bool {
        let Some(state) = self.state.get() else {
            return false;
        };
        let generation = state.generation.load(Ordering::Acquire);
        if generation == 0 {
            return false;
        }
        if state.status.load(Ordering::Acquire) & INVALID != 0 {
            return true;
        }
        let registry = state.registry.load();
        registry
            .as_ref()
            .is_some_and(|r| r.generation != generation || (check_prefix && r.matches(key)))
            || state
                .moved
                .load()
                .as_ref()
                .is_some_and(|keys| keys.contains(key))
    }

    pub(crate) fn plan(&self, key: &[u8]) -> Option<Plan> {
        if !self.matches(key) {
            return None;
        }
        self.state
            .get()?
            .registry
            .load_full()
            .map(|registry| Plan::new(registry, key, self.indexing_options()))
    }
    fn batch(&self, keys: &[&[u8]]) -> io::Result<Option<BatchPlan>> {
        if self.generation() == 0 || !keys.iter().any(|key| self.matches(key)) {
            return Ok(None);
        }
        self.state
            .get()
            .and_then(|state| state.registry.load_full())
            .map(|r| BatchPlan::new(r, keys, self.indexing_options()))
            .transpose()
    }
}

fn matches_prefix(schema: &Schema, key: &[u8]) -> bool {
    schema.prefixes.iter().any(|prefix| key.starts_with(prefix))
}

fn touches(schema: &Schema, intent: Intent<'_>) -> bool {
    match intent {
        Intent::All | Intent::PreserveType => true,
        Intent::HashFields(fields) => fields.iter().any(|name| schema.references(name)),
        Intent::HashPairs(fields) => fields.iter().any(|(name, _)| schema.references(name)),
    }
}

fn bucket(prefix: &[u8], index: &[u8], document: &[u8]) -> [u8; 8] {
    let mut hash = xxhash_rust::xxh3::Xxh3::new();
    hash.update(&(index.len() as u64).to_le_bytes());
    hash.update(index);
    hash.update(document);
    let mut key = [0; 8];
    key[..3].copy_from_slice(prefix);
    key[3..].copy_from_slice(&hash.digest().to_le_bytes()[..5]);
    key
}

/// Decode the user namespace without admitting reserved metadata keys.
pub(super) fn logical_key(physical: &[u8]) -> Option<&[u8]> {
    DatabaseId::split(physical).map(|(_, key)| key)
}

#[derive(Clone)]
struct Record {
    index: Vec<u8>,
    /// The physical key that owns this posting, independent of its display name.
    document: Vec<u8>,
    display: Vec<u8>,
    projection: Vec<u8>,
    sequence: u64,
}

pub(super) struct RecordView<'a> {
    pub source: &'a [u8],
    pub display: &'a [u8],
    pub projection: &'a [u8],
    pub sequence: u64,
}

fn decode(
    raw: &[u8],
    mut emit: impl FnMut(&[u8], RecordView<'_>) -> io::Result<()>,
) -> io::Result<()> {
    let mut raw = raw.strip_prefix(FORMAT).ok_or_else(corrupt)?;
    const HEADER: usize = 24;
    while !raw.is_empty() {
        let head = raw.get(..HEADER).ok_or_else(corrupt)?;
        let index_len = u32::from_le_bytes(head[..4].try_into().unwrap()) as usize;
        let source_len = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
        let display_size = u32::from_le_bytes(head[8..12].try_into().unwrap());
        let display_len = if display_size == SOURCE_NAME {
            0
        } else {
            display_size as usize
        };
        let projection_len = u32::from_le_bytes(head[12..16].try_into().unwrap()) as usize;
        let sequence = u64::from_le_bytes(head[16..24].try_into().unwrap());
        let total = index_len
            .checked_add(source_len)
            .and_then(|n| n.checked_add(display_len))
            .and_then(|n| n.checked_add(projection_len))
            .ok_or_else(corrupt)?;
        let identity = raw
            .get(HEADER..HEADER.checked_add(total).ok_or_else(corrupt)?)
            .ok_or_else(corrupt)?;
        let index = &identity[..index_len];
        let source = &identity[index_len..index_len + source_len];
        let (display, projection) = identity[index_len + source_len..].split_at(display_len);
        let display = if display_size == SOURCE_NAME {
            logical_key(source).ok_or_else(corrupt)?
        } else {
            display
        };
        emit(
            index,
            RecordView {
                source,
                display,
                projection,
                sequence,
            },
        )?;
        raw = &raw[HEADER + total..];
    }
    Ok(())
}

fn records(raw: Option<&[u8]>) -> io::Result<Vec<Record>> {
    let mut result = Vec::new();
    if let Some(raw) = raw {
        decode(raw, |index, view| {
            result.push(Record {
                index: index.to_vec(),
                document: view.source.to_vec(),
                display: view.display.to_vec(),
                projection: view.projection.to_vec(),
                sequence: view.sequence,
            });
            Ok(())
        })?;
    }
    Ok(result)
}

fn corrupt() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid search document order")
}

fn encode(records: &[Record]) -> io::Result<Change<Vec<u8>>> {
    if records.is_empty() {
        return Ok(Change::Delete);
    }
    let mut out = FORMAT.to_vec();
    for record in records {
        let implicit = projection::is_reference(&record.projection)
            && logical_key(&record.document) == Some(record.display.as_slice());
        for size in [
            record.index.len(),
            record.document.len(),
            if implicit {
                SOURCE_NAME as usize
            } else {
                record.display.len()
            },
            record.projection.len(),
        ] {
            out.extend_from_slice(&u32::try_from(size).map_err(|_| corrupt())?.to_le_bytes());
        }
        out.extend_from_slice(&record.sequence.to_le_bytes());
        out.extend_from_slice(&record.index);
        out.extend_from_slice(&record.document);
        if !implicit {
            out.extend_from_slice(&record.display);
        }
        out.extend_from_slice(&record.projection);
    }
    Ok(Change::set(out))
}

/// Resolve compact vectors and HASH metadata under the caller's read guards.
/// A staged view can have its own uncommitted catalog.
#[doc(hidden)]
pub struct Snapshot {
    now: u64,
    registry: Option<Arc<Registry>>,
    hash_metadata: bool,
}

impl Snapshot {
    pub fn new(now: u64, cache: Option<&Cache>) -> Self {
        let registry = cache.and_then(|c| c.state.get()?.registry.load_full());
        Self::with_registry(now, registry)
    }

    fn with_registry(now: u64, registry: Option<Arc<Registry>>) -> Self {
        let hash_metadata = registry.as_ref().is_none_or(|registry| {
            registry
                .indices
                .iter()
                .any(|(_, schema)| schema.has_hash_metadata())
        });
        Self {
            now,
            registry,
            hash_metadata,
        }
    }

    fn metadata_schema(&self, index: &[u8]) -> Option<&Schema> {
        if !self.hash_metadata {
            return None;
        }
        self.registry
            .as_ref()?
            .indices
            .iter()
            .find_map(|(name, schema)| {
                (name == index && schema.has_hash_metadata()).then_some(schema)
            })
    }

    pub fn value<'a, 'b>(
        &mut self,
        key: &[u8],
        raw: &'a [u8],
        lookup: impl Fn(&[u8]) -> Option<&'b [u8]>,
    ) -> io::Result<(Cow<'a, [u8]>, Option<u64>)> {
        self.try_value(key, raw, |source| Ok(lookup(source)))
    }

    pub(crate) fn try_value<'a, B: AsRef<[u8]>>(
        &mut self,
        key: &[u8],
        raw: &'a [u8],
        lookup: impl Fn(&[u8]) -> io::Result<Option<B>>,
    ) -> io::Result<(Cow<'a, [u8]>, Option<u64>)> {
        if !document_key(key) {
            return Ok((
                raw.into(),
                crate::native::hash_field_deadline(raw, self.now)?,
            ));
        }
        if self.registry.is_none()
            && let Some(image) = lookup(CATALOG)?
        {
            *self = Self::with_registry(
                self.now,
                Some(Arc::new(Registry::parse(image.as_ref(), 0)?)),
            );
        }
        let mut deadline = None;
        let mut docs = Vec::new();
        let mut position = 0;
        decode(raw, |index, record| {
            let schema = self.metadata_schema(index);
            let indirect = projection::is_reference(record.projection);
            if indirect || schema.is_some() {
                let source = lookup(record.source)?;
                let source = source.as_ref().map(AsRef::as_ref);
                let mut value = Cow::Borrowed(record.projection);
                if indirect {
                    projection::resolve(value.to_mut(), || source)?;
                }
                if let Some(schema) = schema
                    && let Some(hash) = source
                    && DocumentKind::physical(hash) == Some(DocumentKind::Hash)
                {
                    let (update, at) =
                        projection::observe_hash(&value, schema, record.display, hash, self.now)?;
                    if let Some(update) = update {
                        value = Cow::Owned(update);
                    }
                    deadline = deadline.into_iter().chain(at).min();
                }
                if let Cow::Owned(value) = value {
                    if docs.is_empty() {
                        docs = records(Some(raw))?;
                    }
                    docs[position].projection = value;
                }
            }
            position += 1;
            Ok(())
        })?;
        if !docs.is_empty()
            && let Change::Put { value, .. } = encode(&docs)?
        {
            return Ok((value.into(), deadline));
        }
        Ok((raw.into(), deadline))
    }
}

/// Borrow committed posting facts while the index snapshot is held.
pub(super) fn visit(
    key: &[u8],
    raw: &[u8],
    index: &[u8],
    mut emit: impl FnMut(RecordView<'_>) -> io::Result<()>,
) -> io::Result<bool> {
    if !document_key(key) {
        return Ok(false);
    }
    decode(raw, |name, view| {
        if name == index {
            emit(view)?;
        }
        Ok(())
    })?;
    Ok(true)
}

pub struct Plan {
    indexing: IndexingOptions,
    registry: Arc<Registry>,
    source_position: usize,
    keys: Vec<Vec<u8>>,
}

enum SourceChange<'a> {
    Encoded(Change<Vec<u8>>),
    // The editor proved there is a live field. Reindex on recreation
    // even if the changed field is not referenced by the schema.
    LiveHash(&'a dyn crate::native::HashView),
}

impl Plan {
    pub(crate) fn stage_fields(
        &self,
        backend: &impl NativeBackend,
        now: u64,
        view: &dyn crate::native::HashView,
        names: &[Vec<u8>],
    ) -> io::Result<()> {
        backend.native_transaction(&self.keys(), |rows| {
            Ok((self.field_changes(rows, now, view, names, true)?, ()))
        })
    }
    pub(crate) fn current(&self, raw: Option<&[u8]>) -> bool {
        self.registry.current(raw)
    }
    pub(crate) fn field_changes(
        &self,
        rows: &[Option<EntryRef<'_, [u8]>>],
        now: u64,
        view: &dyn crate::native::HashView,
        names: &[Vec<u8>],
        was_live: bool,
    ) -> io::Result<Vec<TransactionEdit>> {
        let names: Vec<_> = names.iter().map(Vec::as_slice).collect();
        self.registry.check_catalog(&self.keys, rows)?;
        let intent = if was_live {
            Intent::HashFields(&names)
        } else {
            Intent::All
        };
        let mut due = 0;
        view.due(now, &mut |_| due += 1);
        let change = if view.count() > due {
            SourceChange::LiveHash(view)
        } else {
            SourceChange::Encoded(Change::Delete)
        };
        self.changes(rows, intent, now, change, &[], None)
    }
    pub fn from_catalog(
        raw: Option<&[u8]>,
        key: &[u8],
        indexing: IndexingOptions,
    ) -> io::Result<Option<Self>> {
        let Some(raw) = raw else { return Ok(None) };
        let registry = Arc::new(Registry::parse(raw, 0)?);
        Ok(registry
            .accepts(key)
            .then(|| Self::new(registry, key, indexing)))
    }

    fn new(registry: Arc<Registry>, source: &[u8], indexing: IndexingOptions) -> Self {
        let mut keys = vec![CATALOG.to_vec(), source.to_vec()];
        registry.append_buckets(source, &mut keys);
        keys.sort_unstable();
        keys.dedup();
        Self {
            indexing,
            registry,
            source_position: key_position(&keys, source),
            keys,
        }
    }

    pub fn keys(&self) -> Vec<&[u8]> {
        self.keys.iter().map(Vec::as_slice).collect()
    }

    pub fn apply<R>(
        &self,
        entries: &[Option<EntryRef<'_, [u8]>>],
        intent: Intent<'_>,
        now_ms: u64,
        edit: &mut Option<impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R)>,
    ) -> io::Result<(Vec<TransactionEdit>, R)> {
        self.apply_observed(entries, intent, now_ms, false, edit)
    }

    fn apply_observed<R>(
        &self,
        entries: &[Option<EntryRef<'_, [u8]>>],
        intent: Intent<'_>,
        now_ms: u64,
        expired: bool,
        edit: &mut Option<impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R)>,
    ) -> io::Result<(Vec<TransactionEdit>, R)> {
        self.registry.check_catalog(&self.keys, entries)?;
        let old = entries[self.source_position];
        let (change, result) = edit.take().unwrap()(old);
        let change = crate::native::expire_noop(change, expired);
        Ok((
            self.changes(
                entries,
                intent,
                now_ms,
                SourceChange::Encoded(change),
                &[],
                None,
            )?,
            result,
        ))
    }

    fn changes(
        &self,
        entries: &[Option<EntryRef<'_, [u8]>>],
        intent: Intent<'_>,
        now_ms: u64,
        change: SourceChange<'_>,
        preserved: &[Record],
        detected_type: Option<Option<DocumentKind>>,
    ) -> io::Result<Vec<TransactionEdit>> {
        let source = &self.keys[self.source_position];
        let old = entries[self.source_position];
        let mut changes: Vec<_> = (0..entries.len()).map(|_| Change::Keep).collect();
        use projection::Source;
        if !matches!(change, SourceChange::Encoded(Change::Keep)) {
            let logical = logical_key(source).unwrap();
            let new = match &change {
                SourceChange::Encoded(Change::Put { value, .. }) => Some(Source::Encoded(value)),
                SourceChange::LiveHash(v) => Some(Source::LiveHash(*v)),
                _ => None,
            };
            for (name, schema) in &self.registry.indices {
                let doc_position = key_position(&self.keys, &bucket(DOCUMENT, name, source));
                let mut docs = records(current(entries, &changes, doc_position))?;
                let existing = docs
                    .iter()
                    .position(|r| r.index == *name && r.document == *source);
                let live = match new {
                    Some(Source::LiveHash(_)) => schema.source == DocumentKind::Hash,
                    Some(Source::Encoded(v)) => schema.source.matches_live(Some(v), now_ms)?,
                    None => false,
                };
                if !live {
                    if let Some(i) = existing {
                        docs.remove(i);
                        changes[doc_position] = encode(&docs)?;
                    }
                    continue;
                }
                if let Some(record) = preserved.iter().find(|record| record.index == *name) {
                    let mut record = record.clone();
                    record.document = source.clone();
                    if let Some(i) = existing {
                        docs[i] = record;
                    } else {
                        docs.push(record);
                    }
                    changes[doc_position] = encode(&docs)?;
                    continue;
                }
                if detected_type.is_some_and(|kind| kind != Some(schema.source)) {
                    if let Some(i) = existing {
                        docs.remove(i);
                        changes[doc_position] = encode(&docs)?;
                    }
                    continue;
                }
                if !matches_prefix(schema, logical) {
                    continue;
                }
                if existing.is_some()
                    && (matches!(new, Some(Source::LiveHash(_)))
                        || schema.source.matches_live(old.map(|e| e.value), now_ms)?)
                    && !touches(schema, intent)
                {
                    continue;
                }
                let counter_position = key_position(&self.keys, &bucket(COUNTER, name, b""));
                let mut counters = records(current(entries, &changes, counter_position))?;
                let sequence = increment(&mut counters, name)?;
                changes[counter_position] = encode(&counters)?;
                let record = Record {
                    index: name.clone(),
                    document: source.clone(),
                    display: logical.to_vec(),
                    projection: projection::posting(
                        schema,
                        logical,
                        new.unwrap(),
                        now_ms,
                        self.indexing,
                    )?,
                    sequence,
                };
                if let Some(i) = existing {
                    docs[i] = record
                } else {
                    docs.push(record)
                }
                changes[doc_position] = encode(&docs)?;
            }
        }
        if let SourceChange::Encoded(change) = change {
            changes[self.source_position] = change;
        }
        Ok(changes.into_iter().map(Into::into).collect())
    }
}

fn current<'a>(
    entries: &[Option<EntryRef<'a, [u8]>>],
    changes: &'a [Change<Vec<u8>>],
    position: usize,
) -> Option<&'a [u8]> {
    match &changes[position] {
        Change::Keep => entries[position].map(|e| e.value),
        Change::Put { value, .. } => Some(value),
        Change::Delete => None,
    }
}

fn increment(counters: &mut Vec<Record>, index: &[u8]) -> io::Result<u64> {
    if let Some(record) = counters.iter_mut().find(|r| r.index == index) {
        record.sequence = record
            .sequence
            .checked_add(1)
            .ok_or_else(|| io::Error::other("search document identifier exhausted"))?;
        return Ok(record.sequence);
    }
    counters.push(Record {
        index: index.to_vec(),
        document: Vec::new(),
        display: Vec::new(),
        projection: Vec::new(),
        sequence: 1,
    });
    Ok(1)
}

/// A catalog change and initial document identifiers share one storage frame.
pub fn catalog_changes(
    read: &dyn TransactionRead,
    image: Option<&[u8]>,
    indexing: IndexingOptions,
) -> io::Result<Vec<(Vec<u8>, TransactionEdit)>> {
    catalog_changes_inner(read, image, true, None, indexing)
}

/// Schema changes inside an atomic command block install new write rules now;
/// its preexisting documents are scanned only after every command has run.
pub fn catalog_changes_without_scan(
    read: &dyn TransactionRead,
    image: Option<&[u8]>,
) -> io::Result<Vec<(Vec<u8>, TransactionEdit)>> {
    catalog_changes_inner(read, image, false, None, IndexingOptions::default())
}

/// An explicit reindex request remains authoritative when the catalog image
/// also changes, including a serialization-order change.
pub fn catalog_changes_rescan(
    read: &dyn TransactionRead,
    image: &[u8],
    index: &[u8],
    indexing: IndexingOptions,
) -> io::Result<Vec<(Vec<u8>, TransactionEdit)>> {
    catalog_changes_inner(
        read,
        Some(image),
        true,
        Some(&BTreeSet::from([index.to_vec()])),
        indexing,
    )
}

pub fn rescan(
    read: &dyn TransactionRead,
    indices: &BTreeSet<Vec<u8>>,
    indexing: IndexingOptions,
) -> io::Result<Vec<(Vec<u8>, TransactionEdit)>> {
    let Some(image) = read.entry(CATALOG).map(|entry| entry.value) else {
        return Ok(Vec::new());
    };
    Ok(
        catalog_changes_inner(read, Some(image), true, Some(indices), indexing)?
            .into_iter()
            .filter(|(key, _)| key != CATALOG)
            .collect(),
    )
}

fn catalog_changes_inner(
    read: &dyn TransactionRead,
    image: Option<&[u8]>,
    scan: bool,
    force: Option<&BTreeSet<Vec<u8>>>,
    indexing: IndexingOptions,
) -> io::Result<Vec<(Vec<u8>, TransactionEdit)>> {
    let old = read
        .entry(CATALOG)
        .map(|e| Registry::parse(e.value, 0))
        .transpose()?;
    let new = image.map(|raw| Registry::parse(raw, 0)).transpose()?;
    let old_names: BTreeSet<_> = old
        .as_ref()
        .into_iter()
        .flat_map(|r| r.indices.iter().map(|(n, _)| n.as_slice()))
        .collect();
    let new_names: BTreeSet<_> = new
        .as_ref()
        .into_iter()
        .flat_map(|r| r.indices.iter().map(|(n, _)| n.as_slice()))
        .collect();
    let mut pending = BTreeMap::<Vec<u8>, Change<Vec<u8>>>::new();
    if old_names != new_names {
        read.visit_matching(
            &|key, _| key.len() == 8 && (key.starts_with(DOCUMENT) || key.starts_with(COUNTER)),
            &mut |key, entry| {
                let mut records = records(Some(entry.value))?;
                let before = records.len();
                records.retain(|r| new_names.contains(r.index.as_slice()));
                if records.len() != before {
                    pending.insert(key.to_vec(), encode(&records)?);
                }
                Ok(())
            },
        )?;
    }
    if let Some(new) = &new
        && scan
    {
        let now = wall_millis();
        for (name, schema) in &new.indices {
            if force.is_some_and(|indices| !indices.contains(name)) {
                continue;
            }
            if force.is_none()
                && let Some((_, previous)) = old.as_ref().and_then(|registry| {
                    registry
                        .indices
                        .iter()
                        .find(|(old_name, _)| old_name == name)
                })
            {
                let shape = |schema: &Schema| {
                    serde_json::to_vec(&(
                        &schema.source,
                        &schema.options,
                        &schema.language,
                        &schema.stopwords,
                        &schema.prefixes,
                        &schema.fields,
                        &schema.synonyms,
                    ))
                    .map_err(io::Error::other)
                };
                if shape(previous)? == shape(schema)? {
                    continue;
                }
            }
            let counter_key = bucket(COUNTER, name, b"");
            let mut counter = pending_records(read, &pending, &counter_key)?;
            read.visit_matching(
                &|physical, header| {
                    DocumentKind::physical(header) == Some(schema.source)
                        && DatabaseId(0)
                            .logical_key(physical)
                            .is_some_and(|key| matches_prefix(schema, key))
                },
                &mut |physical, entry| {
                    let key = DatabaseId(0).logical_key(physical).unwrap();
                    let sequence = increment(&mut counter, name)?;
                    let doc_key = bucket(DOCUMENT, name, physical);
                    let mut docs = pending_records(read, &pending, &doc_key)?;
                    let record = Record {
                        index: name.clone(),
                        document: physical.to_vec(),
                        display: key.to_vec(),
                        projection: projection::posting(
                            schema,
                            key,
                            projection::Source::Encoded(entry.value),
                            now,
                            indexing,
                        )?,
                        sequence,
                    };
                    if let Some(old) = docs
                        .iter_mut()
                        .find(|old| old.index == *name && old.document == physical)
                    {
                        *old = record;
                    } else {
                        docs.push(record);
                    }
                    pending.insert(doc_key.to_vec(), encode(&docs)?);
                    Ok(())
                },
            )?;
            pending.insert(counter_key.to_vec(), encode(&counter)?);
        }
    }
    pending.insert(
        CATALOG.to_vec(),
        image.map_or(Change::Delete, |v| Change::set(v.to_vec())),
    );
    Ok(pending.into_iter().map(|(k, v)| (k, v.into())).collect())
}

/// Remove a schema and, when requested, the selected database's displayed
/// document keys in the same frame. Physical bindings may differ after RENAME.
/// Other indexes attached to those deleted keys lose their postings as well.
pub fn drop_index_changes(
    read: &dyn TransactionRead,
    image: &[u8],
    index: &[u8],
    database: DatabaseId,
) -> io::Result<Vec<(Vec<u8>, TransactionEdit)>> {
    let registry = Arc::new(Registry::parse(
        read.entry(CATALOG)
            .ok_or_else(|| super::invalid("ERR missing search catalog"))?
            .value,
        0,
    )?);
    let schema = registry
        .indices
        .iter()
        .find_map(|(name, schema)| (name == index).then_some(schema))
        .ok_or_else(|| super::invalid("ERR missing search index"))?;
    let kind = schema.source;
    let validate = kind == DocumentKind::Json
        || schema.fields.iter().any(|field| {
            !field.options.noindex
                && !matches!(
                    field.kind,
                    super::FieldKind::Text | super::FieldKind::Tag(_)
                )
        });
    let evaluator = validate
        .then(|| super::SearchIndex::new(schema.clone()))
        .transpose()?;
    let now = wall_millis();
    let mut snapshot = Snapshot::with_registry(now, Some(registry));
    let mut sources = BTreeSet::new();
    read.visit_matching(&|key, _| document_key(key), &mut |key, entry| {
        let (value, _) = snapshot.value(key, entry.value, |source| {
            read.entry(source).map(|row| row.value)
        })?;
        decode(&value, |name, record| {
            // A posting can outlive its source until the next refresh.
            // Validate the physical binding before following its display name.
            if name == index
                && projection::admitted(record.projection)?
                && kind.matches_live(read.entry(record.source).map(|row| row.value), now)?
                && match &evaluator {
                    Some(index) => index
                        .parse_document(
                            0,
                            record.source,
                            record.display,
                            Arc::from(record.projection),
                            now,
                        )
                        .or_else(|error| {
                            if super::statistics::rejection(&error) {
                                Ok((None, Vec::new()))
                            } else {
                                Err(error)
                            }
                        })?
                        .0
                        .is_some(),
                    None => true,
                }
            {
                let target = database.with_key(record.display, <[u8]>::to_vec);
                if target == record.source || read.entry(&target).is_some() {
                    sources.insert(target);
                }
            }
            Ok(())
        })?;
        Ok(())
    })?;
    let mut pending: BTreeMap<_, _> =
        catalog_changes(read, Some(image), IndexingOptions::default())?
            .into_iter()
            .collect();
    read.visit_matching(&|key, _| document_key(key), &mut |key, entry| {
        let raw = match pending.get(key) {
            Some(
                TransactionEdit::Value(Change::Put { value, .. })
                | TransactionEdit::Put { value, .. },
            ) => Some(value.as_slice()),
            Some(TransactionEdit::Value(Change::Delete)) => None,
            _ => Some(entry.value),
        };
        let mut rows = records(raw)?;
        let before = rows.len();
        rows.retain(|row| !sources.contains(&row.document));
        if before != rows.len() {
            pending.insert(key.to_vec(), encode(&rows)?.into());
        }
        Ok(())
    })?;
    for source in sources {
        pending.insert(source, Change::Delete.into());
    }
    Ok(pending.into_iter().collect())
}

fn pending_records(
    read: &dyn TransactionRead,
    pending: &BTreeMap<Vec<u8>, Change<Vec<u8>>>,
    key: &[u8],
) -> io::Result<Vec<Record>> {
    records(match pending.get(key) {
        Some(Change::Put { value, .. }) => Some(value.as_slice()),
        Some(Change::Delete) => None,
        _ => read.entry(key).map(|e| e.value),
    })
}

/// Retire identifiers left by logical key or hash-field expiration. The source
/// is checked again under the same transaction guards, so a concurrent recreate
/// keeps its newly assigned identifier.
pub fn collect_garbage(
    read: &dyn TransactionRead,
    sources: &[Vec<u8>],
    now_ms: u64,
) -> io::Result<Vec<(Vec<u8>, TransactionEdit)>> {
    let Some(raw) = read.entry(CATALOG) else {
        return Ok(Vec::new());
    };
    let registry = Registry::parse(raw.value, 0)?;
    let mut pending = BTreeMap::new();
    for source in sources {
        let value = read.entry(source).map(|e| e.value);
        for (name, schema) in &registry.indices {
            if schema.source.matches_live(value, now_ms)? {
                continue;
            }
            let key = bucket(DOCUMENT, name, source);
            let mut docs = pending_records(read, &pending, &key)?;
            let before = docs.len();
            docs.retain(|r| r.index != *name || r.document != *source);
            if docs.len() != before {
                pending.insert(key.to_vec(), encode(&docs)?);
            }
        }
    }
    Ok(pending
        .into_iter()
        .map(|(key, change)| (key, change.into()))
        .collect())
}

#[derive(Clone, Copy, PartialEq)]
enum Transfer {
    None,
    Rename,
    Copy,
    Move,
}

/// A prepared multi-key command borrows source rows once and publishes its
/// document identifiers in the same atomic edit vector.
pub struct BatchPlan {
    indexing: IndexingOptions,
    registry: Arc<Registry>,
    // Source order is the command's argument order, independent of lock order.
    source_positions: Vec<usize>,
    keys: Vec<Vec<u8>>,
    transfer: Transfer,
}

impl BatchPlan {
    pub fn from_catalog(
        raw: Option<&[u8]>,
        keys: &[&[u8]],
        indexing: IndexingOptions,
    ) -> io::Result<Option<Self>> {
        let Some(raw) = raw else { return Ok(None) };
        let registry = Arc::new(Registry::parse(raw, 0)?);
        if !keys.iter().any(|key| registry.accepts(key)) {
            return Ok(None);
        }
        Self::new(registry, keys, indexing).map(Some)
    }

    fn new(
        registry: Arc<Registry>,
        sources: &[&[u8]],
        indexing: IndexingOptions,
    ) -> io::Result<Self> {
        let distinct: BTreeSet<_> = sources.iter().copied().collect();
        if distinct.len() != sources.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::DuplicateKey,
            ));
        }
        let mut keys: Vec<_> = sources.iter().map(|key| key.to_vec()).collect();
        keys.push(CATALOG.to_vec());
        for source in sources {
            if registry.accepts(source) {
                registry.append_buckets(source, &mut keys);
            }
        }
        keys.sort_unstable();
        keys.dedup();
        Ok(Self {
            indexing,
            registry,
            source_positions: sources.iter().map(|s| key_position(&keys, s)).collect(),
            keys,
            transfer: Transfer::None,
        })
    }

    fn with_type_probe(mut self) -> Self {
        if let Some(destination) = self
            .source_positions
            .get(1)
            .and_then(|&i| logical_key(&self.keys[i]))
        {
            let probe = DatabaseId(0).with_key(destination, <[u8]>::to_vec);
            if let Err(at) = self.keys.binary_search(&probe) {
                self.keys.insert(at, probe);
                for position in &mut self.source_positions {
                    if *position >= at {
                        *position += 1;
                    }
                }
            }
        }
        self
    }
    fn with_transfer(mut self, transfer: Transfer) -> Self {
        self.transfer = transfer;
        if matches!(transfer, Transfer::Rename | Transfer::Copy) {
            self.with_type_probe()
        } else {
            self
        }
    }
    pub fn renaming(self) -> Self {
        self.with_transfer(Transfer::Rename)
    }
    pub fn copying(self) -> Self {
        self.with_transfer(Transfer::Copy)
    }
    /// MOVE retires the source posting without indexing the destination value.
    pub fn moving(self) -> Self {
        self.with_transfer(Transfer::Move)
    }

    pub fn keys(&self) -> Vec<&[u8]> {
        self.keys.iter().map(Vec::as_slice).collect()
    }

    fn originals<'a>(
        &self,
        entries: &[Option<EntryRef<'a, [u8]>>],
    ) -> Vec<Option<EntryRef<'a, [u8]>>> {
        self.source_positions.iter().map(|&i| entries[i]).collect()
    }

    pub fn apply<R>(
        &self,
        entries: &[Option<EntryRef<'_, [u8]>>],
        now_ms: u64,
        run: &mut Option<
            impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
        >,
    ) -> io::Result<(Vec<TransactionEdit>, R)> {
        self.registry.check_catalog(&self.keys, entries)?;
        let originals = self.originals(entries);
        let (edits, result) = run.take().unwrap()(&originals)?;
        TransactionEdit::validate(&edits, &originals)?;
        Ok((self.changes(entries, edits, now_ms, None)?, result))
    }

    fn changes(
        &self,
        entries: &[Option<EntryRef<'_, [u8]>>],
        edits: Vec<TransactionEdit>,
        now_ms: u64,
        written_keys: Option<&[&[u8]]>,
    ) -> io::Result<Vec<TransactionEdit>> {
        let position = |key: &[u8]| key_position(&self.keys, key);
        let mut renamed = Vec::new();
        let mut detected_type = (self.transfer == Transfer::Move).then_some(None);
        if matches!(self.transfer, Transfer::Rename | Transfer::Copy)
            && let &[source_at, destination_at] = self.source_positions.as_slice()
            && let [
                source_edit,
                TransactionEdit::Value(Change::Put { value, .. })
                | TransactionEdit::Put { value, .. },
            ] = edits.as_slice()
            && entries[source_at].is_some_and(|old| old.value == value)
            && let (Some(old_name), Some(new_name)) = (
                logical_key(&self.keys[source_at]),
                logical_key(&self.keys[destination_at]),
            )
        {
            let source = &self.keys[source_at];
            let destination = &self.keys[destination_at];
            let probe = DatabaseId(0).with_key(new_name, <[u8]>::to_vec);
            let probe_value = if probe == *destination {
                Some(value.as_slice())
            } else if probe == *source
                && matches!(source_edit, TransactionEdit::Value(Change::Delete))
            {
                None
            } else {
                entries[position(&probe)].map(|row| row.value)
            };
            detected_type = Some(probe_value.and_then(DocumentKind::physical));
            if self.transfer == Transfer::Rename
                && matches!(source_edit, TransactionEdit::Value(Change::Delete))
            {
                for (index, schema) in &self.registry.indices {
                    let key = bucket(DOCUMENT, index, source);
                    let existing = records(entries[position(&key)].map(|row| row.value))?;
                    if let Some(record) = existing
                        .iter()
                        .find(|r| r.index == *index && r.document == *source)
                    {
                        let mut record = record.clone();
                        if detected_type == Some(Some(schema.source)) {
                            match (
                                matches_prefix(schema, old_name),
                                matches_prefix(schema, new_name),
                            ) {
                                (true, true) => record.display = new_name.to_vec(),
                                (false, false) => {}
                                _ => continue,
                            }
                        }
                        // An attachment can leave the prefix that updates it.
                        projection::resolve(&mut record.projection, || {
                            entries[source_at].map(|row| row.value)
                        })?;
                        record.document = destination.clone();
                        renamed.push(record);
                    }
                }
            }
        }
        let mut changes: Vec<TransactionEdit> =
            (0..entries.len()).map(|_| Change::Keep.into()).collect();
        for (source_index, (&source_at, edit)) in
            self.source_positions.iter().zip(edits).enumerate()
        {
            let source = &self.keys[source_at];
            let edit = match edit {
                TransactionEdit::Patch { patch, access } => {
                    let row = entries[source_at].expect("validated patch predecessor");
                    // Indexes admit only HASH/JSON. Unchanged type prefixes of
                    // other live values need neither a full image nor a new
                    // projection. Arbitrary document/type edits take the same
                    // indexing path as a complete value replacement.
                    if !self.registry.accepts(source)
                        || (patch.preserves_prefix(2)
                            && Intent::PreserveType.non_document(Some(row)))
                    {
                        changes[source_at] = TransactionEdit::Patch { patch, access };
                        continue;
                    }
                    let mut value = row.value.to_vec();
                    patch.apply(&mut value)?;
                    TransactionEdit::Put {
                        value,
                        expires_at: row.expires_at,
                        no_evict: row.no_evict,
                        access,
                    }
                }
                other => other,
            };
            let (change, protection, mut access) = match edit {
                TransactionEdit::Value(change) => (change, None, Default::default()),
                TransactionEdit::Put {
                    value,
                    expires_at,
                    no_evict,
                    access,
                } => (Change::Put { value, expires_at }, Some(no_evict), access),
                metadata => {
                    // Deadline/protection/representation edits retain the
                    // existing posting identity and captured projection.
                    changes[source_at] = metadata;
                    continue;
                }
            };
            if matches!(change, Change::Keep) {
                continue;
            }
            if !self.registry.accepts(source) {
                changes[source_at] = transferred_protection(change.into(), protection, access);
                continue;
            }
            let plan = Plan::new(self.registry.clone(), source, self.indexing);
            // A plan may refer to an earlier source (including reserved
            // metadata). Materialize only those dependencies actually read.
            let mut patched = BTreeMap::new();
            for key in &plan.keys {
                let i = position(key);
                if let TransactionEdit::Patch { patch, .. } = &changes[i] {
                    let mut value = entries[i]
                        .expect("validated patch predecessor")
                        .value
                        .to_vec();
                    patch.apply(&mut value)?;
                    patched.insert(i, value);
                }
            }
            let rows: Vec<_> = plan
                .keys
                .iter()
                .map(|key| {
                    let i = position(key);
                    match &changes[i] {
                        TransactionEdit::ContainerDelta(_) | TransactionEdit::Access(_) => {
                            unreachable!("validated byte edits")
                        }
                        TransactionEdit::Value(Change::Keep) | TransactionEdit::Touch => entries[i],
                        TransactionEdit::Value(Change::Delete) => None,
                        TransactionEdit::Patch { access, .. } => entries[i].map(|entry| EntryRef {
                            allocated_bytes: patched[&i].capacity()
                                + std::mem::size_of::<TransactionEdit>()
                                + access.allocated_bytes(),
                            access: match access {
                                crate::AccessMetadata::Preserve => entry.access,
                                _ => access.reference(),
                            },
                            access_word: access.word().unwrap_or(entry.access_word),
                            value: patched[&i].as_slice(),
                            expires_at: entry.expires_at,
                            no_evict: entry.no_evict,
                        }),
                        TransactionEdit::Value(Change::Put { value, expires_at })
                        | TransactionEdit::Representation { value, expires_at } => Some(EntryRef {
                            allocated_bytes: value.capacity()
                                + std::mem::size_of::<TransactionEdit>(),
                            access: entries[i].and_then(|entry| entry.access),
                            access_word: entries[i].map_or(0, |entry| entry.access_word),
                            no_evict: entries[i].is_some_and(|entry| entry.no_evict),
                            value: value.as_slice(),
                            expires_at: *expires_at,
                        }),
                        TransactionEdit::Put {
                            value,
                            expires_at,
                            no_evict,
                            access,
                        } => Some(EntryRef {
                            allocated_bytes: value.capacity()
                                + std::mem::size_of::<TransactionEdit>()
                                + access.allocated_bytes(),
                            access: match access {
                                crate::AccessMetadata::Preserve => {
                                    entries[i].and_then(|entry| entry.access)
                                }
                                _ => access.reference(),
                            },
                            access_word: access
                                .word()
                                .unwrap_or_else(|| entries[i].map_or(0, |entry| entry.access_word)),
                            no_evict: *no_evict,
                            value: value.as_slice(),
                            expires_at: *expires_at,
                        }),
                        TransactionEdit::Metadata {
                            expires_at,
                            no_evict,
                        } => entries[i].map(|entry| EntryRef {
                            allocated_bytes: entry.allocated_bytes,
                            access: entries[i].and_then(|entry| entry.access),
                            access_word: entries[i].map_or(0, |entry| entry.access_word),
                            no_evict: *no_evict,
                            value: entry.value,
                            expires_at: *expires_at,
                        }),
                        TransactionEdit::Expiration(expires_at) => {
                            entries[i].map(|entry| EntryRef {
                                allocated_bytes: entry.allocated_bytes,
                                access: entries[i].and_then(|entry| entry.access),
                                access_word: entries[i].map_or(0, |entry| entry.access_word),
                                no_evict: entry.no_evict,
                                value: entry.value,
                                expires_at: *expires_at,
                            })
                        }
                    }
                })
                .collect();
            let preserved = if source_index == 1 {
                renamed.as_slice()
            } else {
                &[]
            };
            let intent = if written_keys.is_none_or(|keys| keys.contains(&source.as_slice())) {
                Intent::All
            } else {
                Intent::HashFields(&[])
            };
            let updated = plan.changes(
                &rows,
                intent,
                now_ms,
                SourceChange::Encoded(change),
                preserved,
                if source_index == 1 {
                    detected_type
                } else {
                    None
                },
            )?;
            for (key, edit) in plan.keys.iter().zip(updated) {
                if !matches!(edit, TransactionEdit::Value(Change::Keep)) {
                    changes[position(key)] = if key == source {
                        transferred_protection(edit, protection, std::mem::take(&mut access))
                    } else {
                        edit
                    };
                }
            }
        }
        Ok(changes)
    }
}

fn transferred_protection(
    edit: TransactionEdit,
    protection: Option<bool>,
    access: crate::AccessMetadata,
) -> TransactionEdit {
    match (edit, protection) {
        (TransactionEdit::Value(Change::Put { value, expires_at }), Some(no_evict)) => {
            TransactionEdit::Put {
                value,
                expires_at,
                no_evict,
                access,
            }
        }
        (edit, _) => edit,
    }
}

pub fn transaction<B: NativeBackend + ?Sized, R>(
    backend: &B,
    keys: &[&[u8]],
    run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
) -> io::Result<R> {
    transaction_mode(backend, keys, Transfer::None, run)
}

/// Extend an already-computed, distinct-key scope edit with its index writes.
/// The caller supplies the same borrowed snapshot used to produce `changes`.
/// Deletes remove the document before field selection and can omit the key.
/// Other keys outside `written_keys` contain passive field-expiration cleanup. Their
/// ordinary value edits still notify watchers, while live documents keep IDs.
pub fn scope_changes(
    read: &dyn TransactionRead,
    changes: Vec<(Vec<u8>, TransactionEdit)>,
    now_ms: u64,
    written_keys: &[&[u8]],
    indexing: IndexingOptions,
) -> io::Result<Vec<(Vec<u8>, TransactionEdit)>> {
    let keys: Vec<_> = changes.iter().map(|(key, _)| key.as_slice()).collect();
    let Some(plan) = BatchPlan::from_catalog(
        read.entry(CATALOG).map(|entry| entry.value),
        &keys,
        indexing,
    )?
    else {
        return Ok(changes);
    };
    drop(keys);
    let entries: Vec<_> = plan.keys.iter().map(|key| read.entry(key)).collect();
    let originals = plan.originals(&entries);
    let edits: Vec<_> = changes.into_iter().map(|(_, edit)| edit).collect();
    TransactionEdit::validate(&edits, &originals)?;
    let changes = plan.changes(&entries, edits, now_ms, Some(written_keys))?;
    Ok(plan
        .keys
        .into_iter()
        .zip(changes)
        .filter(|(_, edit)| !matches!(edit, TransactionEdit::Value(Change::Keep)))
        .collect())
}

/// Exchange the key attachments while preserving each posting's committed
/// projection, display name and identifier. A database swap is not a reindex.
pub fn swap_changes(
    read: &dyn TransactionRead,
    mut changes: Vec<(Vec<u8>, TransactionEdit)>,
    first: DatabaseId,
    second: DatabaseId,
) -> io::Result<Vec<(Vec<u8>, TransactionEdit)>> {
    if first == second {
        return Ok(changes);
    }
    let Some(catalog) = read.entry(CATALOG) else {
        return Ok(changes);
    };
    Registry::parse(catalog.value, 0)?;
    let mut pending = BTreeMap::<Vec<u8>, Change<Vec<u8>>>::new();
    let mut moves = Vec::new();
    read.visit_matching(&|key, _| document_key(key), &mut |key, entry| {
        let mut rows = records(Some(entry.value))?;
        let mut keep = Vec::with_capacity(rows.len());
        let before = moves.len();
        for mut record in rows.drain(..) {
            let destination = if let Some(logical) = first.logical_key(&record.document) {
                Some(second.with_key(logical, <[u8]>::to_vec))
            } else {
                second
                    .logical_key(&record.document)
                    .map(|logical| first.with_key(logical, <[u8]>::to_vec))
            };
            if let Some(destination) = destination {
                projection::resolve(&mut record.projection, || {
                    read.entry(&record.document).map(|row| row.value)
                })?;
                record.document = destination;
                moves.push(record);
            } else {
                keep.push(record);
            }
        }
        if moves.len() != before {
            pending.insert(key.to_vec(), encode(&keep)?);
        }
        Ok(())
    })?;
    for record in moves {
        let key = bucket(DOCUMENT, &record.index, &record.document);
        let mut rows = pending_records(read, &pending, &key)?;
        rows.push(record);
        pending.insert(key.to_vec(), encode(&rows)?);
    }
    changes.extend(
        pending
            .into_iter()
            .map(|(key, change)| (key, change.into())),
    );
    Ok(changes)
}

pub fn rename<B: NativeBackend + ?Sized, R>(
    backend: &B,
    keys: &[&[u8]],
    run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
) -> io::Result<R> {
    transaction_mode(backend, keys, Transfer::Rename, run)
}

/// Commit a database MOVE and its source posting retirement in one frame.
pub fn move_between<B: NativeBackend + ?Sized, R>(
    backend: &B,
    keys: &[&[u8]],
    run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
) -> io::Result<R> {
    transaction_mode(backend, keys, Transfer::Move, run)
}

type BatchRun<'a> =
    dyn FnMut(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, ())> + 'a;
type UpdateRun<'a> = dyn FnMut(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, ()) + 'a;

fn transaction_mode<B: NativeBackend + ?Sized, R>(
    backend: &B,
    keys: &[&[u8]],
    transfer: Transfer,
    run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
) -> io::Result<R> {
    let mut run = Some(run);
    let mut out = None;
    let mut adapt = |entries: &[Option<EntryRef<'_, [u8]>>]| {
        let (edits, value) = run.take().unwrap()(entries)?;
        out = Some(value);
        Ok((edits, ()))
    };
    transaction_mode_inner(backend, keys, transfer, &mut adapt as &mut BatchRun<'_>)?;
    Ok(out.unwrap())
}

#[inline(never)]
fn transaction_mode_inner<B: NativeBackend + ?Sized>(
    backend: &B,
    keys: &[&[u8]],
    transfer: Transfer,
    run: &mut BatchRun<'_>,
) -> io::Result<()> {
    let Some(cache) = backend.native_search_cache() else {
        return backend.native_transaction(keys, run);
    };
    let generation = cache.generation();
    let mut run = Some(run);
    if let Some(mut plan) = cache.batch(keys)? {
        plan = plan.with_transfer(transfer);
        let attempt = backend.native_transaction(&plan.keys(), |entries| {
            plan.apply(entries, backend.native_time_millis(), &mut run)
        });
        match attempt {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock && run.is_some() => {}
            result => return result,
        }
    } else {
        let result = backend.native_transaction(keys, |entries| {
            if cache.generation() != generation
                || (generation != 0 && keys.iter().any(|key| cache.matches(key)))
            {
                return Ok(((0..keys.len()).map(|_| Change::Keep.into()).collect(), None));
            }
            run.take().unwrap()(entries).map(|(edits, result)| (edits, Some(result)))
        })?;
        if let Some(result) = result {
            return Ok(result);
        }
    }
    backend.native_search_scope(|read| {
        let plan = BatchPlan::from_catalog(
            read.try_entry(CATALOG)?.map(|e| e.value),
            keys,
            cache.indexing_options(),
        )?;
        let (keys, edits, result) = if let Some(mut plan) = plan {
            plan = plan.with_transfer(transfer);
            let rows = plan
                .keys
                .iter()
                .map(|key| read.try_entry(key))
                .collect::<io::Result<Vec<_>>>()?;
            let (edits, result) = plan.apply(&rows, backend.native_time_millis(), &mut run)?;
            (plan.keys, edits, result)
        } else {
            let rows = keys
                .iter()
                .map(|key| read.try_entry(key))
                .collect::<io::Result<Vec<_>>>()?;
            let (edits, result) = run.take().unwrap()(&rows)?;
            TransactionEdit::validate(&edits, &rows)?;
            (keys.iter().map(|k| k.to_vec()).collect(), edits, result)
        };
        let changes = keys
            .into_iter()
            .zip(edits)
            .filter(|(_, edit)| !matches!(edit, TransactionEdit::Value(Change::Keep)))
            .collect::<Vec<_>>();
        for (key, edit) in &changes {
            crate::native::note_subexpiry_edit(&backend, key, edit);
        }
        Ok((changes, result))
    })
}

fn apply_if_unindexed<'a, V, R>(
    cache: &Cache,
    generation: u64,
    key: &[u8],
    edit: &mut Option<impl FnOnce(Option<EntryRef<'a, [u8]>>) -> (Change<V>, R)>,
    entry: Option<EntryRef<'a, [u8]>>,
) -> (Change<V>, Option<R>) {
    if cache.requires_index(generation, key) {
        return (Change::Keep, None);
    }
    let (change, result) = edit.take().unwrap()(entry);
    (change, Some(result))
}

pub fn update<B: NativeBackend + ?Sized, R>(
    backend: &B,
    key: &[u8],
    intent: Intent<'_>,
    edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
) -> io::Result<R> {
    let Some(cache) = backend.native_search_cache() else {
        return backend.native_update(key, edit);
    };
    let generation = cache.generation();
    let mut edit = Some(edit);
    let plan = cache.plan(key);
    if plan.is_none() {
        let result = backend.native_update(key, |entry| {
            apply_if_unindexed(cache, generation, key, &mut edit, entry)
        })?;
        if let Some(result) = result {
            return Ok(result);
        }
    }
    let mut out = None;
    let mut adapt = |entry: Option<EntryRef<'_, [u8]>>| {
        let (change, result) = edit.take().unwrap()(entry);
        out = Some(result);
        (change, ())
    };
    update_indexed_slow(
        backend,
        cache,
        key,
        intent,
        plan,
        &mut adapt as &mut UpdateRun<'_>,
    )?;
    Ok(out.unwrap())
}

#[cold]
#[inline(never)]
fn update_indexed_slow<B: NativeBackend + ?Sized>(
    backend: &B,
    cache: &Cache,
    key: &[u8],
    intent: Intent<'_>,
    plan: Option<Plan>,
    edit: &mut UpdateRun<'_>,
) -> io::Result<()> {
    let mut edit = Some(edit);
    if let Some(plan) = plan {
        let attempt = backend.native_transaction_observed(
            &plan.keys(),
            plan.source_position,
            |entries, expired| {
                plan.apply_observed(
                    entries,
                    intent,
                    backend.native_time_millis(),
                    expired && backend.native_lazy_expiry_enabled(),
                    &mut edit,
                )
            },
        );
        match attempt {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock && edit.is_some() => {}
            result => return result,
        }
    }
    backend.native_search_scope(|read| {
        let plan = Plan::from_catalog(
            read.try_entry(CATALOG)?.map(|e| e.value),
            key,
            cache.indexing_options(),
        )?;
        let (source, expired) = read.try_observed_entry(key)?;
        let expired = expired && backend.native_lazy_expiry_enabled();
        let Some(plan) = plan else {
            let (change, result) = edit.take().unwrap()(source);
            let change = crate::native::expire_noop(change, expired);
            let change = change.into();
            crate::native::note_subexpiry_edit(backend, key, &change);
            return Ok((vec![(key.to_vec(), change)], result));
        };
        let entries: Vec<_> = plan
            .keys
            .iter()
            .map(|current| {
                if current.as_slice() == key {
                    Ok(source)
                } else {
                    read.try_entry(current)
                }
            })
            .collect::<io::Result<_>>()?;
        let (changes, result) = plan.apply_observed(
            &entries,
            intent,
            backend.native_time_millis(),
            expired,
            &mut edit,
        )?;
        let edits = plan
            .keys
            .into_iter()
            .zip(changes)
            .filter(|(_, change)| !matches!(change, TransactionEdit::Value(Change::Keep)))
            .collect::<Vec<_>>();
        for (key, edit) in &edits {
            crate::native::note_subexpiry_edit(backend, key, edit);
        }
        Ok((edits, result))
    })
}

/// Borrow ordinary replacement bytes directly. The allocation for an indexed
/// source is delayed until its atomic source-and-metadata transaction runs.
pub fn borrowed_update<'a, B: NativeBackend + ?Sized, R>(
    backend: &B,
    key: &[u8],
    edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
) -> io::Result<R> {
    let Some(cache) = backend.native_search_cache() else {
        return backend.native_update_borrowed(key, edit);
    };
    let generation = cache.generation();
    let mut edit = Some(edit);
    if !cache.matches(key) {
        let result = backend.native_update_borrowed(key, |entry| {
            apply_if_unindexed(cache, generation, key, &mut edit, entry)
        })?;
        if let Some(result) = result {
            return Ok(result);
        }
    }
    update(backend, key, Intent::All, |entry| {
        let (change, result) = edit.take().unwrap()(entry);
        (crate::native::owned(change), result)
    })
}

#[cfg(all(test, feature = "persistence"))]
#[path = "../../../tests/unit/native/search/order/tests.rs"]
mod tests;
