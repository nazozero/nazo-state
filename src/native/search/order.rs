//! Document identifiers belong to an index and commit with the source mutation.
//! Small reserved keys keep the metadata outside every logical database. Hash
//! collisions share a bucket whose records retain their complete identities.
use super::{DocumentKind, IndexingOptions, Schema, projection};
use crate::native::{NativeBackend, WriteIntent as Intent};
use crate::{Change, DatabaseId, EntryRef, TransactionEdit, TransactionRead};
use arc_swap::ArcSwapOption;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
};

pub use crate::native::catalog::SEARCH as CATALOG;
const DOCUMENT: &[u8] = b"\xffFD";
const COUNTER: &[u8] = b"\xffFC";
const FORMAT: &[u8] = b"FO\x02";
const LEGACY_FORMAT: &[u8] = b"FO\x01";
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
    let unique: BTreeSet<_> = keys.iter().copied().collect();
    let keys: Vec<_> = unique.into_iter().collect();
    transaction(backend, &keys, |rows| {
        let count = rows.iter().filter(|row| row.is_some()).count();
        let edits = rows
            .iter()
            .map(|row| {
                if row.is_some() {
                    Change::Delete.into()
                } else {
                    Change::Keep.into()
                }
            })
            .collect();
        Ok((edits, count))
    })
}

pub fn flushes(_selected: Option<DatabaseId>, key: &[u8]) -> bool {
    // Redis Search clears its global registries for a FLUSHDB notification,
    // including a notification originating in a database other than DB 0.
    key == CATALOG || key.len() == 8 && (key.starts_with(DOCUMENT) || key.starts_with(COUNTER))
}

pub fn flush_changes(
    read: &dyn TransactionRead,
    selected: Option<DatabaseId>,
) -> io::Result<Vec<(Vec<u8>, TransactionEdit)>> {
    let mut changes = Vec::new();
    read.visit(&mut |key, _| {
        if flushes(selected, key) {
            changes.push((key.to_vec(), Change::Delete.into()));
        }
        Ok(())
    })?;
    Ok(changes)
}

#[derive(Deserialize)]
struct Stored(
    Vec<(Vec<u8>, Schema)>,
    serde::de::IgnoredAny,
    serde::de::IgnoredAny,
    #[serde(default)] u64,
);

struct Registry {
    image: Vec<u8>,
    indices: Vec<(Vec<u8>, Schema)>,
    epoch: u64,
    generation: u64,
}

impl Registry {
    fn parse(raw: &[u8], generation: u64) -> io::Result<Self> {
        let Stored(indices, _, _, epoch) = serde_json::from_slice(raw).map_err(io::Error::other)?;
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
    pub fn indexing_options(&self) -> IndexingOptions {
        let value = self.indexing.load(Ordering::Acquire);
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
        if options.min_stem < 2 || options.min_phonetic == 0 {
            return Err(super::invalid("ERR invalid minimum stem length"));
        }
        self.indexing.store(
            u64::from(options.min_stem) | (u64::from(options.min_phonetic) << 32),
            Ordering::Release,
        );
        Ok(())
    }

    pub(crate) fn publish(&self, raw: Option<&[u8]>) {
        let generation = self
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
        self.status.store(status, Ordering::Release);
        let registry = parsed.ok().flatten().map(Arc::new);
        if raw.is_none() {
            self.moved_buckets
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clear();
            self.moved.store(None);
        }
        self.registry.store(registry);
    }

    /// Remember bindings whose physical logical name differs from their display
    /// name. This covers moves outside an index prefix without consulting a
    /// catalog that may be published later in the same atomic frame.
    #[inline]
    pub(crate) fn note_metadata(&self, key: &[u8], raw: Option<&[u8]>) {
        if key.len() != 8 || !key.starts_with(DOCUMENT) {
            return;
        }
        self.note_document_metadata(key, raw);
    }

    #[inline(never)]
    fn note_document_metadata(&self, key: &[u8], raw: Option<&[u8]>) {
        let mut moved = BTreeSet::new();
        if let Some(raw) = raw
            && decode(raw, |_, view| {
                // A posting can be published before its catalog in the same
                // frame. The binding itself records whether its displayed key
                // differs; no old schema or another index's prefix can hide it.
                if logical_key(&view.source) != Some(view.display) {
                    moved.insert(view.source.into_owned());
                }
                Ok(())
            })
            .is_err()
        {
            // FD writers own their bucket guard, not the FT guard. Preserve
            // concurrent catalog publication's presence bit while retaining
            // the existing conservative parse-error flag.
            self.status.fetch_or(INVALID, Ordering::Release);
            return;
        }
        if moved.is_empty() && self.moved.load().is_none() {
            return;
        }
        let mut buckets = self.moved_buckets.lock().unwrap_or_else(|p| p.into_inner());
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
        self.moved.store((!all.is_empty()).then(|| Arc::new(all)));
    }

    /// Presence is also available to consumers that compile no query commands
    /// while another dependency enables the core Search feature.
    pub(crate) fn has_catalog(&self) -> bool {
        self.status.load(Ordering::Acquire) & CATALOG_PRESENT != 0
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// The catalog records index and flush identities in the same atomic frame
    /// as schema edits. Final-image publication cannot erase DROP/CREATE events.
    pub fn instance(&self, name: &[u8]) -> Option<(u64, u64)> {
        let registry = self.registry.load();
        let registry = registry.as_ref()?;
        let (_, schema) = registry.indices.iter().find(|(index, _)| index == name)?;
        Some((schema.incarnation, registry.epoch))
    }

    pub fn matches(&self, key: &[u8]) -> bool {
        let generation = self.generation();
        if generation == 0 {
            return false;
        }
        if self.status.load(Ordering::Acquire) & INVALID != 0 {
            return true;
        }
        let registry = self.registry.load();
        registry
            .as_ref()
            .is_some_and(|r| r.generation != generation || r.matches(key))
            || self
                .moved
                .load()
                .as_ref()
                .is_some_and(|keys| keys.contains(key))
    }

    fn plan(&self, key: &[u8]) -> Option<Plan> {
        if self.generation() == 0 || !self.matches(key) {
            return None;
        }
        self.registry
            .load_full()
            .map(|registry| Plan::new(registry, key, self.indexing_options()))
    }
    fn batch(&self, keys: &[&[u8]]) -> io::Result<Option<BatchPlan>> {
        if self.generation() == 0 || !keys.iter().any(|key| self.matches(key)) {
            return Ok(None);
        }
        self.registry
            .load_full()
            .map(|r| BatchPlan::new(r, keys, self.indexing_options()))
            .transpose()
    }
}

fn matches_prefix(schema: &Schema, key: &[u8]) -> bool {
    schema.prefixes.iter().any(|prefix| key.starts_with(prefix))
}

fn wall_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

fn matches_type(schema: &Schema, raw: Option<&[u8]>) -> bool {
    matches!(
        (schema.source, raw),
        (
            DocumentKind::Hash,
            Some([0xff, b'h' | b'H' | b'e' | b'E', ..])
        ) | (DocumentKind::Json, Some([0xff, b'j', ..]))
    )
}

fn matches_live_type(schema: &Schema, raw: Option<&[u8]>, now_ms: u64) -> io::Result<bool> {
    if !matches_type(schema, raw) {
        return Ok(false);
    }
    if schema.source == DocumentKind::Hash {
        return crate::native::hash_value_alive(raw.unwrap(), now_ms);
    }
    Ok(true)
}

fn touches(schema: &Schema, intent: Intent<'_>) -> bool {
    let indexed = |name: &[u8]| {
        schema.options.references(name)
            || schema
                .fields
                .iter()
                .any(|f| (!f.options.noindex || f.options.sortable) && f.source == name)
    };
    match intent {
        Intent::All | Intent::PreserveType => true,
        Intent::HashFields(fields) => fields.iter().any(|name| indexed(name)),
        Intent::HashPairs(fields) => fields.iter().any(|(name, _)| indexed(name)),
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

fn legacy_document_bucket(index: &[u8], source: &[u8]) -> Option<[u8; 8]> {
    let logical = DatabaseId(0).logical_key(source)?;
    if logical.first() != Some(&0xff) {
        return None;
    }
    let old = bucket(DOCUMENT, index, logical);
    (old != bucket(DOCUMENT, index, source)).then_some(old)
}

fn document_buckets(index: &[u8], source: &[u8]) -> impl Iterator<Item = [u8; 8]> {
    std::iter::once(bucket(DOCUMENT, index, source)).chain(legacy_document_bucket(index, source))
}

/// Decode the user namespace without admitting reserved metadata keys.
pub(super) fn logical_key(physical: &[u8]) -> Option<&[u8]> {
    if physical.first() == Some(&0xff) {
        physical.get(9..)
    } else {
        Some(physical)
    }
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
    pub source: std::borrow::Cow<'a, [u8]>,
    pub display: &'a [u8],
    pub projection: &'a [u8],
    pub sequence: u64,
}

fn decode(
    raw: &[u8],
    mut emit: impl FnMut(&[u8], RecordView<'_>) -> io::Result<()>,
) -> io::Result<()> {
    let (mut raw, legacy) = if let Some(raw) = raw.strip_prefix(FORMAT) {
        (raw, false)
    } else if let Some(raw) = raw.strip_prefix(LEGACY_FORMAT) {
        (raw, true)
    } else {
        return Err(corrupt());
    };
    while !raw.is_empty() {
        let header_size = if legacy { 16 } else { 24 };
        let head = raw.get(..header_size).ok_or_else(corrupt)?;
        let index_len = u32::from_le_bytes(head[..4].try_into().unwrap()) as usize;
        let source_len = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
        let display_len = if legacy {
            0
        } else {
            u32::from_le_bytes(head[8..12].try_into().unwrap()) as usize
        };
        let projection_len = if legacy {
            0
        } else {
            u32::from_le_bytes(head[12..16].try_into().unwrap()) as usize
        };
        let sequence = u64::from_le_bytes(head[header_size - 8..].try_into().unwrap());
        let total = index_len
            .checked_add(source_len)
            .and_then(|n| n.checked_add(display_len))
            .and_then(|n| n.checked_add(projection_len))
            .ok_or_else(corrupt)?;
        let identity = raw
            .get(header_size..header_size.checked_add(total).ok_or_else(corrupt)?)
            .ok_or_else(corrupt)?;
        let index = &identity[..index_len];
        let source = &identity[index_len..index_len + source_len];
        let display = if legacy {
            source
        } else {
            &identity[index_len + source_len..index_len + source_len + display_len]
        };
        let projection = &identity[index_len + source_len + display_len..];
        let source = if legacy && source.first() == Some(&0xff) {
            std::borrow::Cow::Owned(DatabaseId(0).with_key(source, <[u8]>::to_vec))
        } else {
            std::borrow::Cow::Borrowed(source)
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
        raw = &raw[header_size + total..];
    }
    Ok(())
}

fn records(raw: Option<&[u8]>) -> io::Result<Vec<Record>> {
    let mut result = Vec::new();
    if let Some(raw) = raw {
        decode(raw, |index, view| {
            result.push(Record {
                index: index.to_vec(),
                document: view.source.into_owned(),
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
        for size in [
            record.index.len(),
            record.document.len(),
            record.display.len(),
            record.projection.len(),
        ] {
            out.extend_from_slice(&u32::try_from(size).map_err(|_| corrupt())?.to_le_bytes());
        }
        out.extend_from_slice(&record.sequence.to_le_bytes());
        out.extend_from_slice(&record.index);
        out.extend_from_slice(&record.document);
        out.extend_from_slice(&record.display);
        out.extend_from_slice(&record.projection);
    }
    Ok(Change::set(out))
}

/// Borrow committed posting facts while the index snapshot is held.
pub(super) fn visit(
    key: &[u8],
    raw: &[u8],
    index: &[u8],
    mut emit: impl FnMut(RecordView<'_>),
) -> io::Result<bool> {
    if key.len() != 8 || !key.starts_with(DOCUMENT) {
        return Ok(false);
    }
    decode(raw, |name, view| {
        if name == index {
            emit(view);
        }
        Ok(())
    })?;
    Ok(true)
}

pub struct Plan {
    indexing: IndexingOptions,
    registry: Arc<Registry>,
    source: Vec<u8>,
    keys: Vec<Vec<u8>>,
}

impl Plan {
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
        let logical = logical_key(source).unwrap();
        let mut keys = vec![CATALOG.to_vec(), source.to_vec()];
        for (name, schema) in &registry.indices {
            keys.extend(document_buckets(name, source).map(|key| key.to_vec()));
            if matches_prefix(schema, logical) {
                keys.push(bucket(COUNTER, name, b"").to_vec());
            }
        }
        keys.sort_unstable();
        keys.dedup();
        Self {
            indexing,
            registry,
            source: source.to_vec(),
            keys,
        }
    }

    pub fn keys(&self) -> Vec<&[u8]> {
        self.keys.iter().map(Vec::as_slice).collect()
    }

    fn source_position(&self) -> usize {
        self.keys.binary_search(&self.source).unwrap()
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
        let position = |key: &[u8]| {
            self.keys
                .binary_search_by(|k| k.as_slice().cmp(key))
                .unwrap()
        };
        if entries[position(CATALOG)].map(|e| e.value) != Some(self.registry.image.as_slice()) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let source = position(&self.source);
        let old = entries[source];
        let (change, result) = edit.take().unwrap()(old);
        let change = crate::native::expire_noop(change, expired);
        Ok((
            self.changes(entries, intent, now_ms, change, &[], None)?,
            result,
        ))
    }

    fn changes(
        &self,
        entries: &[Option<EntryRef<'_, [u8]>>],
        intent: Intent<'_>,
        now_ms: u64,
        change: Change<Vec<u8>>,
        preserved: &[Record],
        detected_type: Option<Option<DocumentKind>>,
    ) -> io::Result<Vec<TransactionEdit>> {
        let position = |key: &[u8]| {
            self.keys
                .binary_search_by(|k| k.as_slice().cmp(key))
                .unwrap()
        };
        let source = position(&self.source);
        let old = entries[source];
        let mut changes: Vec<_> = (0..entries.len()).map(|_| Change::Keep).collect();
        if !matches!(change, Change::Keep) {
            let logical = logical_key(&self.source).unwrap();
            let new = match &change {
                Change::Put { value, .. } => Some(value.as_slice()),
                _ => None,
            };
            for (name, schema) in &self.registry.indices {
                let doc_position = position(&bucket(DOCUMENT, name, &self.source));
                let mut docs = records(current(entries, &changes, doc_position))?;
                // FO1 bucket hashes used DB 0 logical keys. Escaped ff-prefixed
                // names therefore need both guards until their first mutation
                // atomically migrates the record to its physical-key bucket.
                if let Some(legacy_key) = legacy_document_bucket(name, &self.source) {
                    let legacy_position = position(&legacy_key);
                    let mut legacy = records(current(entries, &changes, legacy_position))?;
                    let before = legacy.len();
                    legacy.retain(|record| {
                        if record.index != *name || record.document != self.source {
                            return true;
                        }
                        if !docs.iter().any(|current| {
                            current.index == *name && current.document == self.source
                        }) {
                            docs.push(record.clone());
                        }
                        false
                    });
                    if before != legacy.len() {
                        changes[legacy_position] = encode(&legacy)?;
                        changes[doc_position] = encode(&docs)?;
                    }
                }
                let existing = docs
                    .iter()
                    .position(|r| r.index == *name && r.document == self.source);
                if !matches_live_type(schema, new, now_ms)? {
                    if let Some(i) = existing {
                        docs.remove(i);
                        changes[doc_position] = encode(&docs)?;
                    }
                    continue;
                }
                if let Some(record) = preserved.iter().find(|record| record.index == *name) {
                    let mut record = record.clone();
                    record.document = self.source.clone();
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
                    && matches_live_type(schema, old.map(|e| e.value), now_ms)?
                    && !touches(schema, intent)
                {
                    continue;
                }
                let counter_position = position(&bucket(COUNTER, name, b""));
                let mut counters = records(current(entries, &changes, counter_position))?;
                let sequence = increment(&mut counters, name)?;
                changes[counter_position] = encode(&counters)?;
                let record = Record {
                    index: name.clone(),
                    document: self.source.clone(),
                    display: logical.to_vec(),
                    projection: projection::capture(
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
        changes[source] = change;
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
/// also changes, including a format upgrade or serialization-order change.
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
        read.visit(&mut |key, entry| {
            if key.len() == 8 && (key.starts_with(DOCUMENT) || key.starts_with(COUNTER)) {
                let mut records = records(Some(entry.value))?;
                let before = records.len();
                records.retain(|r| new_names.contains(r.index.as_slice()));
                if records.len() != before {
                    pending.insert(key.to_vec(), encode(&records)?);
                }
            }
            Ok(())
        })?;
    }
    if let Some(new) = &new
        && scan
    {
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
            read.visit(&mut |physical, entry| {
                let Some(key) = DatabaseId(0).logical_key(physical) else {
                    return Ok(());
                };
                if !matches_prefix(schema, key) || !matches_type(schema, Some(entry.value)) {
                    return Ok(());
                }
                let sequence = increment(&mut counter, name)?;
                let doc_key = bucket(DOCUMENT, name, physical);
                let mut docs = pending_records(read, &pending, &doc_key)?;
                if let Some(legacy_key) = legacy_document_bucket(name, physical) {
                    let mut legacy = pending_records(read, &pending, &legacy_key)?;
                    let before = legacy.len();
                    legacy.retain(|r| r.index != *name || r.document != physical);
                    if before != legacy.len() {
                        pending.insert(legacy_key.to_vec(), encode(&legacy)?);
                    }
                }
                let record = Record {
                    index: name.clone(),
                    document: physical.to_vec(),
                    display: key.to_vec(),
                    projection: projection::capture(
                        schema,
                        key,
                        entry.value,
                        wall_millis(),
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
            })?;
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
    let stored: Stored = serde_json::from_slice(
        read.entry(CATALOG)
            .ok_or_else(|| super::invalid("ERR missing search catalog"))?
            .value,
    )
    .map_err(io::Error::other)?;
    let schema = stored
        .0
        .into_iter()
        .find_map(|(name, schema)| (name == index).then_some(schema))
        .ok_or_else(|| super::invalid("ERR missing search index"))?;
    let validate = schema.source == DocumentKind::Json
        || schema.fields.iter().any(|field| {
            !field.options.noindex
                && !matches!(
                    field.kind,
                    super::FieldKind::Text | super::FieldKind::Tag(_)
                )
        });
    let evaluator = validate
        .then(|| super::SearchIndex::new(schema))
        .transpose()?;
    let mut sources = BTreeSet::new();
    read.visit(&mut |key, entry| {
        if key.len() == 8 && key.starts_with(DOCUMENT) {
            decode(entry.value, |name, record| {
                if name == index
                    && projection::admitted(record.projection)?
                    && match &evaluator {
                        Some(index) => index
                            .parse_document(0, record.display, Arc::from(record.projection))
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
                    sources.insert(database.with_key(record.display, <[u8]>::to_vec));
                }
                Ok(())
            })?;
        }
        Ok(())
    })?;
    let mut pending: BTreeMap<_, _> =
        catalog_changes(read, Some(image), IndexingOptions::default())?
            .into_iter()
            .collect();
    read.visit(&mut |key, entry| {
        if key.len() != 8 || !key.starts_with(DOCUMENT) {
            return Ok(());
        }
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
        if read.entry(&source).is_some() {
            pending.insert(source, Change::Delete.into());
        }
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
            if matches_live_type(schema, value, now_ms)? {
                continue;
            }
            for key in document_buckets(name, source) {
                let mut docs = pending_records(read, &pending, &key)?;
                let before = docs.len();
                docs.retain(|r| r.index != *name || r.document != *source);
                if docs.len() != before {
                    pending.insert(key.to_vec(), encode(&docs)?);
                }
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
    sources: Vec<Vec<u8>>,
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
                keys.extend(Plan::new(registry.clone(), source, indexing).keys);
            }
        }
        keys.sort_unstable();
        keys.dedup();
        Ok(Self {
            indexing,
            registry,
            sources: sources.iter().map(|s| s.to_vec()).collect(),
            keys,
            transfer: Transfer::None,
        })
    }

    fn with_type_probe(mut self) -> Self {
        if let Some(destination) = self.sources.get(1).and_then(|source| logical_key(source)) {
            self.keys
                .push(DatabaseId(0).with_key(destination, <[u8]>::to_vec));
            self.keys.sort_unstable();
            self.keys.dedup();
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

    pub fn apply<R>(
        &self,
        entries: &[Option<EntryRef<'_, [u8]>>],
        now_ms: u64,
        run: &mut Option<
            impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
        >,
    ) -> io::Result<(Vec<TransactionEdit>, R)> {
        let position = |key: &[u8]| {
            self.keys
                .binary_search_by(|k| k.as_slice().cmp(key))
                .unwrap()
        };
        if entries[position(CATALOG)].map(|e| e.value) != Some(self.registry.image.as_slice()) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let originals: Vec<_> = self
            .sources
            .iter()
            .map(|key| entries[position(key)])
            .collect();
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
        let position = |key: &[u8]| {
            self.keys
                .binary_search_by(|k| k.as_slice().cmp(key))
                .unwrap()
        };
        let mut renamed = Vec::new();
        let mut detected_type = (self.transfer == Transfer::Move).then_some(None);
        if matches!(self.transfer, Transfer::Rename | Transfer::Copy)
            && let [source, destination] = self.sources.as_slice()
            && let [
                source_edit,
                TransactionEdit::Value(Change::Put { value, .. })
                | TransactionEdit::Put { value, .. },
            ] = edits.as_slice()
            && entries[position(source)].is_some_and(|old| old.value == value)
            && let (Some(old_name), Some(new_name)) =
                (logical_key(source), logical_key(destination))
        {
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
            detected_type = Some(probe_value.and_then(|raw| {
                if matches!(raw, [0xff, b'h' | b'H' | b'e' | b'E', ..]) {
                    Some(DocumentKind::Hash)
                } else if raw.starts_with(&[0xff, b'j']) {
                    Some(DocumentKind::Json)
                } else {
                    None
                }
            }));
            if self.transfer == Transfer::Rename
                && matches!(source_edit, TransactionEdit::Value(Change::Delete))
            {
                for (index, schema) in &self.registry.indices {
                    let mut existing = Vec::new();
                    for key in document_buckets(index, source) {
                        existing.extend(records(entries[position(&key)].map(|row| row.value))?);
                    }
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
                        if record.projection.is_empty() {
                            record.projection = projection::capture(
                                schema,
                                &record.display,
                                value,
                                now_ms,
                                self.indexing,
                            )?;
                        }
                        record.document = destination.clone();
                        renamed.push(record);
                    }
                }
            }
        }
        let mut changes: Vec<TransactionEdit> =
            (0..entries.len()).map(|_| Change::Keep.into()).collect();
        for (source_index, (source, edit)) in self.sources.iter().zip(edits).enumerate() {
            let edit = match edit {
                TransactionEdit::Patch { patch, access } => {
                    let row = entries[position(source)].expect("validated patch predecessor");
                    // Indexes admit only HASH/JSON. Unchanged type prefixes of
                    // other live values need neither a full image nor a new
                    // projection. Arbitrary document/type edits take the same
                    // indexing path as a complete value replacement.
                    if !self.registry.accepts(source)
                        || (patch.preserves_prefix(2)
                            && crate::native::value_type(row.value)
                                .is_ok_and(|kind| !matches!(kind, "hash" | "ReJSON-RL")))
                    {
                        changes[position(source)] = TransactionEdit::Patch { patch, access };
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
                    changes[position(source)] = metadata;
                    continue;
                }
            };
            if matches!(change, Change::Keep) {
                continue;
            }
            if !self.registry.accepts(source) {
                changes[position(source)] =
                    transferred_protection(change.into(), protection, access);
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
                change,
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
/// Keys outside `written_keys` contain passive field-expiration cleanup. Their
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
    let originals: Vec<_> = changes.iter().map(|(key, _)| read.entry(key)).collect();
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
    now_ms: u64,
) -> io::Result<Vec<(Vec<u8>, TransactionEdit)>> {
    if first == second {
        return Ok(changes);
    }
    let registry = read
        .entry(CATALOG)
        .map(|entry| Registry::parse(entry.value, 0))
        .transpose()?;
    let Some(registry) = registry else {
        return Ok(changes);
    };
    let mut pending = BTreeMap::<Vec<u8>, Change<Vec<u8>>>::new();
    let mut moves = Vec::new();
    read.visit(&mut |key, entry| {
        if key.len() != 8 || !key.starts_with(DOCUMENT) {
            return Ok(());
        }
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
                if record.projection.is_empty()
                    && let Some(source) = read.entry(&record.document)
                    && let Some((_, schema)) = registry
                        .indices
                        .iter()
                        .find(|(name, _)| *name == record.index)
                {
                    record.projection = projection::capture(
                        schema,
                        &record.display,
                        source.value,
                        now_ms,
                        IndexingOptions::default(),
                    )?;
                }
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

fn transaction_mode<B: NativeBackend + ?Sized, R>(
    backend: &B,
    keys: &[&[u8]],
    transfer: Transfer,
    run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
) -> io::Result<R> {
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
            read.entry(CATALOG).map(|e| e.value),
            keys,
            cache.indexing_options(),
        )?;
        let (keys, edits, result) = if let Some(mut plan) = plan {
            plan = plan.with_transfer(transfer);
            let rows: Vec<_> = plan.keys.iter().map(|key| read.entry(key)).collect();
            let (edits, result) = plan.apply(&rows, backend.native_time_millis(), &mut run)?;
            (plan.keys, edits, result)
        } else {
            let rows: Vec<_> = keys.iter().map(|key| read.entry(key)).collect();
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
    if let Some(plan) = cache.plan(key) {
        let attempt = backend.native_transaction_observed(
            &plan.keys(),
            plan.source_position(),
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
    } else {
        let result = backend.native_update(key, |entry| {
            if cache.generation() != generation || (generation != 0 && cache.matches(key)) {
                return (Change::Keep, None);
            }
            let (change, result) = edit.take().unwrap()(entry);
            (change, Some(result))
        })?;
        if let Some(result) = result {
            return Ok(result);
        }
    }
    backend.native_search_scope(|read| {
        let plan = Plan::from_catalog(
            read.entry(CATALOG).map(|e| e.value),
            key,
            cache.indexing_options(),
        )?;
        let (source, expired) = read.observed_entry(key);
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
                    source
                } else {
                    read.entry(current)
                }
            })
            .collect();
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

pub(crate) fn owned(change: Change<&[u8]>) -> Change<Vec<u8>> {
    match change {
        Change::Keep => Change::Keep,
        Change::Delete => Change::Delete,
        Change::Put { value, expires_at } => Change::Put {
            value: value.to_vec(),
            expires_at,
        },
    }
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
            if cache.generation() != generation || (generation != 0 && cache.matches(key)) {
                return (Change::Keep, None);
            }
            let (change, result) = edit.take().unwrap()(entry);
            (change, Some(result))
        })?;
        if let Some(result) = result {
            return Ok(result);
        }
    }
    update(backend, key, Intent::All, |entry| {
        let (change, result) = edit.take().unwrap()(entry);
        (owned(change), result)
    })
}

#[cfg(all(test, feature = "persistence"))]
mod tests;

#[cfg(test)]
#[test]
fn unrelated_metadata_images_do_not_poison_the_search_cache() {
    for catalog_present in [false, true] {
        for native_api in [false, true] {
            let store = crate::ByteStore::new(4);
            if catalog_present {
                store.put(CATALOG, b"[[],[],[]]", None).unwrap();
            }
            let before = store.search_cache().generation();
            let status = store.search_cache().status.load(Ordering::Acquire);
            let raw = b"not an FO document record".as_slice();
            for key in [
                b"".as_slice(),
                b"ordinary",
                b"ordinary:long-key",
                b"\xffFD1234",
                b"\xffFD123456",
                b"\xffFC12345",
                b"\xffFT12345",
                b"xFD12345",
            ] {
                if native_api {
                    store.native_put(key, raw).unwrap();
                } else {
                    store.replace_many_slice(&[(key, raw)]).unwrap();
                }
                assert_eq!(
                    store.search_cache().status.load(Ordering::Acquire),
                    status,
                    "unrelated key entered document metadata publication"
                );
                assert_eq!(store.search_cache().generation(), before);
                assert_eq!(store.opaque_search_catalog(), catalog_present);
                assert!(!store.search_cache().matches(b"unrelated-control"));
                assert_eq!(store.get_owned(key).as_deref(), Some(raw));
            }
        }
    }
}
