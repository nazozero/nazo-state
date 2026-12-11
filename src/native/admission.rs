//! Admission for native mutations when Search's indexing algorithms are absent.
//!
//! Raw byte operations retain their opaque contract. They invalidate this cold
//! dependency summary when they publish Search metadata. Native callbacks check
//! it under their final source guards. A dirty summary uses one all-shard scope,
//! never an unbounded optimistic retry. Empty stores allocate no summary.
use super::{NativeBackend, WriteIntent, search_format};
use crate::{ByteEdit, Change, EntryRef, TransactionEdit, TransactionRead};
use parking_lot::{RwLock, RwLockReadGuard};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    io,
    sync::atomic::{AtomicU8, Ordering},
};

const EMPTY: u8 = 0;
const DIRTY: u8 = 1;
const READY: u8 = 2;
const INVALID: u8 = 3;

#[derive(Default)]
pub struct Cache {
    state: AtomicU8,
    registry: RwLock<Option<Box<Registry>>>,
}

#[derive(Default)]
pub(crate) struct Registry {
    hash: Vec<Vec<u8>>,
    json: Vec<Vec<u8>>,
    bound: BTreeSet<Vec<u8>>,
}

pub(crate) enum Admission<'a> {
    Empty,
    Invalid,
    Ready(RwLockReadGuard<'a, Option<Box<Registry>>>),
}

pub(crate) fn metadata(key: &[u8]) -> bool {
    key == search_format::CATALOG
        || key.len() == 8
            && (key.starts_with(search_format::DOCUMENT) || key.starts_with(search_format::COUNTER))
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid retained Search metadata",
    )
}
fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "this native mutation requires the Search capability",
    )
}

#[derive(Debug)]
struct Refresh;
impl std::fmt::Display for Refresh {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("retained Search metadata needs a guarded snapshot")
    }
}
impl std::error::Error for Refresh {}
fn refresh_required() -> io::Error {
    io::Error::new(io::ErrorKind::WouldBlock, Refresh)
}
fn refresh_error(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|error| error.is::<Refresh>())
}

impl Cache {
    /// Called under the metadata row's mutation guard. An in-flight native
    /// operation that already checked its source is ordered before this opaque
    /// import; subsequent operations rebuild while holding every shard guard.
    pub(crate) fn note(&self, key: &[u8]) {
        if metadata(key) {
            self.state.store(DIRTY, Ordering::Release);
        }
    }

    pub(crate) fn note_removals(&self) {
        if self.state.load(Ordering::Acquire) != EMPTY {
            self.state.store(DIRTY, Ordering::Release);
        }
    }

    pub(crate) fn empty(&self) -> bool {
        self.state.load(Ordering::Acquire) == EMPTY
    }

    pub(crate) fn dirty(&self) -> bool {
        self.state.load(Ordering::Acquire) == DIRTY
    }

    pub(crate) fn admission(&self) -> Option<Admission<'_>> {
        match self.state.load(Ordering::Acquire) {
            EMPTY => Some(Admission::Empty),
            DIRTY => None,
            READY => Some(Admission::Ready(self.registry.read())),
            INVALID => Some(Admission::Invalid),
            _ => unreachable!("closed admission state"),
        }
    }

    /// The caller owns every shard guard. No metadata publisher can race with
    /// either the snapshot or clearing DIRTY, including snapshot replacement.
    pub(crate) fn refresh(&self, read: &dyn TransactionRead) {
        if !self.dirty() {
            return;
        }
        let parsed = Registry::read(read);
        let mut registry = self.registry.write();
        let state = match parsed {
            Ok(value)
                if value.hash.is_empty() && value.json.is_empty() && value.bound.is_empty() =>
            {
                *registry = None;
                EMPTY
            }
            Ok(value) => {
                *registry = Some(Box::new(value));
                READY
            }
            Err(_) => {
                *registry = None;
                INVALID
            }
        };
        self.state.store(state, Ordering::Release);
    }
}

#[derive(Deserialize)]
struct Stored(
    Vec<(Vec<u8>, search_format::Schema<Vec<u8>>)>,
    serde::de::IgnoredAny,
    serde::de::IgnoredAny,
    #[serde(default)] u64,
);

impl Registry {
    fn read(read: &dyn TransactionRead) -> io::Result<Self> {
        Self::read_with(read, &[])
    }

    fn read_with(read: &dyn TransactionRead, overrides: &[(&[u8], &[u8])]) -> io::Result<Self> {
        let mut result = Self::default();
        let catalog = overrides
            .iter()
            .rev()
            .find_map(|&(key, value)| (key == search_format::CATALOG).then_some(value))
            .or_else(|| read.entry(search_format::CATALOG).map(|row| row.value));
        if let Some(raw) = catalog {
            let Stored(indices, _, _, _epoch) =
                serde_json::from_slice(raw).map_err(|_| invalid())?;
            for (_, schema) in indices {
                let prefixes = match schema.source {
                    search_format::DocumentKind::Hash => &mut result.hash,
                    search_format::DocumentKind::Json => &mut result.json,
                };
                prefixes.extend(schema.prefixes);
            }
        }
        let mut record = |key: &[u8], raw: &[u8]| -> io::Result<()> {
            if key.len() != 8 {
                return Ok(());
            }
            if key.starts_with(search_format::DOCUMENT) {
                search_format::decode(raw, |_, record| {
                    let _ = (record.display, record.projection, record.sequence);
                    result.bound.insert(record.source.into_owned());
                    Ok(())
                })?;
            } else if key.starts_with(search_format::COUNTER) {
                search_format::decode(raw, |_, _| Ok(()))?;
            }
            Ok(())
        };
        read.visit(&mut |key, row| {
            if !overrides.iter().any(|(changed, _)| *changed == key) {
                record(key, row.value)?;
            }
            Ok(())
        })?;
        for (position, &(key, raw)) in overrides.iter().enumerate() {
            if !overrides[position + 1..]
                .iter()
                .any(|(later, _)| *later == key)
            {
                record(key, raw)?;
            }
        }
        result.hash.sort_unstable();
        result.hash.dedup();
        result.json.sort_unstable();
        result.json.dedup();
        Ok(result)
    }

    fn owns(&self, key: &[u8], old: Option<&[u8]>, new: Option<&[u8]>) -> bool {
        if self.bound.contains(key) {
            return true;
        }
        let Some(key) = search_format::logical_key(key) else {
            return false;
        };
        let matches = |value: Option<&[u8]>| match value {
            Some([0xff, b'h' | b'H' | b'e' | b'E', ..]) => {
                self.hash.iter().any(|prefix| key.starts_with(prefix))
            }
            Some([0xff, b'j', ..]) => self.json.iter().any(|prefix| key.starts_with(prefix)),
            _ => false,
        };
        matches(old) || matches(new)
    }
}

impl Admission<'_> {
    pub(crate) fn empty(&self) -> bool {
        matches!(self, Self::Empty)
    }
    fn mutation(&self, key: &[u8], old: Option<&[u8]>, new: Option<&[u8]>) -> io::Result<()> {
        if metadata(key) {
            return Err(unsupported());
        }
        match self {
            Self::Empty => Ok(()),
            Self::Invalid => Err(invalid()),
            Self::Ready(registry) if registry.as_ref().unwrap().owns(key, old, new) => {
                Err(unsupported())
            }
            Self::Ready(_) => Ok(()),
        }
    }

    pub(crate) fn put(&self, key: &[u8], old: Option<&[u8]>, value: &[u8]) -> io::Result<()> {
        self.mutation(key, old, Some(value))
    }

    pub(crate) fn change<V: AsRef<[u8]>>(
        &self,
        key: &[u8],
        old: Option<EntryRef<'_, [u8]>>,
        change: &Change<V>,
    ) -> io::Result<()> {
        match change {
            Change::Keep => Ok(()),
            Change::Delete if old.is_none() => Ok(()),
            Change::Delete => self.mutation(key, old.map(|row| row.value), None),
            Change::Put { value, .. } => self.put(key, old.map(|row| row.value), value.as_ref()),
        }
    }

    fn patch(
        &self,
        key: &[u8],
        old: Option<EntryRef<'_, [u8]>>,
        patch: &crate::BytePatch,
    ) -> io::Result<()> {
        if patch.is_empty() {
            return Ok(());
        }
        let row = old.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "byte patch requires a live value",
            )
        })?;
        patch.validate(row.value)?;
        let mut header = [0; 2];
        let length = row.value.len().min(header.len());
        header[..length].copy_from_slice(&row.value[..length]);
        for (offset, bytes) in patch.segments() {
            if offset < length {
                let count = bytes.len().min(length - offset);
                header[offset..offset + count].copy_from_slice(&bytes[..count]);
            }
        }
        self.mutation(key, Some(row.value), Some(&header[..length]))
    }

    fn edit(
        &self,
        key: &[u8],
        old: Option<EntryRef<'_, [u8]>>,
        edit: &TransactionEdit,
    ) -> io::Result<()> {
        match edit {
            TransactionEdit::Value(change) => self.change(key, old, change),
            TransactionEdit::Put { value, .. } | TransactionEdit::Representation { value, .. } => {
                self.put(key, old.map(|row| row.value), value)
            }
            TransactionEdit::Patch { patch, .. } => self.patch(key, old, patch),
            TransactionEdit::Metadata { expires_at, .. }
            | TransactionEdit::Expiration(expires_at)
                if metadata(key) && old.is_some_and(|row| row.expires_at != *expires_at) =>
            {
                Err(unsupported())
            }
            TransactionEdit::Metadata { .. }
            | TransactionEdit::Expiration(_)
            | TransactionEdit::Touch => Ok(()),
        }
    }

    fn edits(
        &self,
        keys: &[&[u8]],
        rows: &[Option<EntryRef<'_, [u8]>>],
        edits: &[TransactionEdit],
    ) -> io::Result<()> {
        TransactionEdit::validate(edits, rows)?;
        for ((key, old), edit) in keys.iter().zip(rows).zip(edits) {
            self.edit(key, *old, edit)?;
        }
        Ok(())
    }
}

pub(crate) fn update<B: NativeBackend + ?Sized, R>(
    backend: &B,
    key: &[u8],
    edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
) -> io::Result<R> {
    let Some(cache) = backend.native_admission_cache() else {
        return backend.native_unindexed_update(key, |row, expired| {
            let (change, result) = edit(row);
            (
                super::expire_noop(change, expired && backend.native_lazy_expiry_enabled()),
                result,
            )
        });
    };
    let mut edit = Some(edit);
    let mut rejected = None;
    let attempt = backend.native_unindexed_update(key, |row, expired| {
        let Some(admission) = cache.admission() else {
            return (Change::Keep, Ok(None));
        };
        let (change, result) = edit.take().unwrap()(row);
        let change = super::expire_noop(change, expired && backend.native_lazy_expiry_enabled());
        match admission.change(key, row, &change) {
            Ok(()) => {
                if let Change::Put { value, .. } = &change
                    && super::has_subexpiry(value)
                {
                    backend.native_note_subexpiry(key);
                }
                (change, Ok(Some(result)))
            }
            Err(error) => {
                rejected = Some((change, result));
                (Change::Keep, Err(error))
            }
        }
    })??;
    if let Some(result) = attempt {
        return Ok(result);
    }
    backend.native_admission_scope(|read| {
        cache.refresh(read);
        let (row, expired) = read.observed_entry(key);
        let (change, result) = edit.take().unwrap()(row);
        let change = super::expire_noop(change, expired && backend.native_lazy_expiry_enabled());
        if let Err(error) = cache.admission().unwrap().change(key, row, &change) {
            rejected = Some((change, result));
            return Err(error);
        }
        let edit = change.into();
        super::note_subexpiry_edit(backend, key, &edit);
        Ok((vec![(key.to_vec(), edit)], result))
    })
}

pub(crate) fn transaction<B: NativeBackend + ?Sized, R>(
    backend: &B,
    keys: &[&[u8]],
    edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
) -> io::Result<R> {
    transaction_with_publish::<true, _, _, _>(backend, keys, edit, || {})
}

pub(crate) fn transaction_with_publish<
    const BASIC: bool,
    B: NativeBackend + ?Sized,
    R,
    P: FnOnce(),
>(
    backend: &B,
    keys: &[&[u8]],
    edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
    published: P,
) -> io::Result<R> {
    let Some(cache) = backend.native_admission_cache() else {
        return if BASIC {
            backend.native_unindexed_transaction(keys, edit)
        } else {
            backend.native_unindexed_transaction_with_publish(keys, edit, published)
        };
    };
    let mut edit = Some(edit);
    let mut published = Some(published);
    let mut rejected = None;
    let mut callback = |rows: &[Option<EntryRef<'_, [u8]>>]| {
        let Some(admission) = cache.admission() else {
            return Err(refresh_required());
        };
        let (edits, result) = edit.take().unwrap()(rows)?;
        if let Err(error) = admission.edits(keys, rows, &edits) {
            rejected = Some((edits, result));
            return Err(error);
        }
        Ok((edits, Some(result)))
    };
    let attempt = if BASIC {
        backend.native_unindexed_transaction(keys, &mut callback)
    } else {
        backend.native_unindexed_transaction_with_publish(keys, &mut callback, || {
            published.take().unwrap()();
        })
    };
    match attempt {
        Ok(Some(result)) => return Ok(result),
        Err(error) if refresh_error(&error) && edit.is_some() => {}
        Err(error) => return Err(error),
        Ok(None) => unreachable!("successful callback supplies its result"),
    }
    backend.native_admission_scope_with_publish(
        |read| {
            cache.refresh(read);
            let rows: Vec<_> = keys.iter().map(|key| read.entry(key)).collect();
            let (mut edits, result) = edit.take().unwrap()(&rows)?;
            if keys.len() == 1
                && read.expired(keys[0])
                && backend.native_lazy_expiry_enabled()
                && let Some(edit) = edits.first_mut()
                && matches!(
                    edit,
                    TransactionEdit::Value(Change::Keep) | TransactionEdit::Touch
                )
            {
                *edit = Change::Delete.into();
            }
            if let Err(error) = cache.admission().unwrap().edits(keys, &rows, &edits) {
                rejected = Some((edits, result));
                return Err(error);
            }
            let changes = keys
                .iter()
                .zip(edits)
                .map(|(key, edit)| {
                    super::note_subexpiry_edit(backend, key, &edit);
                    (key.to_vec(), edit)
                })
                .collect();
            Ok((changes, result))
        },
        || {
            if !BASIC {
                published.take().unwrap()();
            }
        },
    )
}

pub(crate) fn transaction_lookup<B: NativeBackend + ?Sized, R>(
    backend: &B,
    keys: &[&[u8]],
    edit: impl FnOnce(
        &[Option<EntryRef<'_, [u8]>>],
        &dyn Fn(usize) -> bool,
    ) -> io::Result<(Vec<TransactionEdit>, R)>,
) -> io::Result<R> {
    let Some(cache) = backend.native_admission_cache() else {
        return backend.native_unindexed_transaction_lookup(keys, edit);
    };
    let mut edit = Some(edit);
    let mut rejected = None;
    let attempt = backend.native_unindexed_transaction_lookup(keys, |rows, expired| {
        let Some(admission) = cache.admission() else {
            return Err(refresh_required());
        };
        let (edits, result) = edit.take().unwrap()(rows, expired)?;
        if let Err(error) = admission.edits(keys, rows, &edits) {
            rejected = Some((edits, result));
            return Err(error);
        }
        Ok((edits, Some(result)))
    });
    match attempt {
        Ok(Some(result)) => return Ok(result),
        Err(error) if refresh_error(&error) && edit.is_some() => {}
        Err(error) => return Err(error),
        Ok(None) => unreachable!("successful callback supplies its result"),
    }
    backend.native_admission_scope(|read| {
        cache.refresh(read);
        let rows: Vec<_> = keys.iter().map(|key| read.entry(key)).collect();
        let (edits, result) = edit.take().unwrap()(&rows, &|i| {
            backend.native_lazy_expiry_enabled() && keys.get(i).is_some_and(|key| read.expired(key))
        })?;
        if let Err(error) = cache.admission().unwrap().edits(keys, &rows, &edits) {
            rejected = Some((edits, result));
            return Err(error);
        }
        let changes = keys
            .iter()
            .zip(edits)
            .map(|(key, edit)| {
                super::note_subexpiry_edit(backend, key, &edit);
                (key.to_vec(), edit)
            })
            .collect();
        Ok((changes, result))
    })
}

pub(crate) fn byte_edit<B: NativeBackend + ?Sized, R>(
    backend: &B,
    key: &[u8],
    intent: WriteIntent<'_>,
    prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(ByteEdit, R)>,
) -> io::Result<R> {
    let Some(cache) = backend.native_admission_cache() else {
        return backend.native_unindexed_byte_edit(key, intent, prepare);
    };
    let mut prepare = Some(prepare);
    let mut rejected = None;
    let attempt = backend.native_unindexed_byte_edit(key, intent, |row| {
        let Some(admission) = cache.admission() else {
            return Err(refresh_required());
        };
        let (edit, result) = prepare.take().unwrap()(row)?;
        let admitted = match &edit {
            ByteEdit::Value(change) => admission.change(key, row, change),
            ByteEdit::Patch(patch) => admission.patch(key, row, patch),
        };
        if let Err(error) = admitted {
            rejected = Some((edit, result));
            return Err(error);
        }
        Ok((edit, Some(result)))
    });
    match attempt {
        Ok(Some(result)) => return Ok(result),
        Err(error) if refresh_error(&error) && prepare.is_some() => {}
        Err(error) => return Err(error),
        Ok(None) => unreachable!("successful callback supplies its result"),
    }
    transaction(backend, &[key], |rows| {
        let (edit, result) = prepare.take().unwrap()(rows[0])?;
        let edit = match edit {
            ByteEdit::Value(change) => change.into(),
            ByteEdit::Patch(patch) => TransactionEdit::Patch {
                patch,
                access: crate::AccessMetadata::Preserve,
            },
        };
        Ok((vec![edit], result))
    })
}

/// A bounded queued group is validated against its last accepted predecessor.
/// The caller holds every shard guard when raw metadata appears in this group.
/// Opaque imports update only this provisional routing view until WAL commit.
#[cfg(all(feature = "persistence", target_os = "linux"))]
pub(crate) fn plan_puts(
    cache: &Cache,
    read: &dyn TransactionRead,
    requests: &[(&[u8], &[u8], bool)],
) -> Vec<Option<io::Error>> {
    let initial = cache.admission().expect("refreshed with every guard held");
    let mut decisions: Vec<Option<io::Error>> = Vec::with_capacity(requests.len());
    let mut overrides = Vec::new();
    let mut virtual_registry: Option<io::Result<Registry>> = None;
    for (position, &(key, value, native)) in requests.iter().enumerate() {
        let previous = requests[..position]
            .iter()
            .zip(&decisions)
            .rev()
            .find_map(|(&(old_key, old_value, _), error)| {
                (old_key == key && error.is_none()).then_some(old_value)
            })
            .or_else(|| read.entry(key).map(|row| row.value));
        let error = if native {
            match &virtual_registry {
                None => initial.put(key, previous, value),
                Some(Ok(registry))
                    if metadata(key) || registry.owns(key, previous, Some(value)) =>
                {
                    Err(unsupported())
                }
                Some(Ok(_)) => Ok(()),
                Some(Err(_)) => Err(invalid()),
            }
            .err()
        } else {
            None
        };
        if error.is_none() && metadata(key) {
            overrides.push((key, value));
            virtual_registry = Some(Registry::read_with(read, &overrides));
        }
        decisions.push(error);
    }
    decisions
}

/// Source expiry already preserves the stored projection in full builds.
/// Reserved metadata needs a final guarded comparison of its actual deadline.
pub(crate) fn expire_metadata<B: NativeBackend + ?Sized>(
    backend: &B,
    key: &[u8],
    at: Option<std::time::Instant>,
    accept: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<bool>,
) -> io::Result<bool> {
    transaction(backend, &[key], |rows| {
        let accepted = accept(rows[0])? && rows[0].is_some();
        let edit = if accepted && rows[0].unwrap().expires_at != at {
            TransactionEdit::Expiration(at)
        } else {
            Change::Keep.into()
        };
        Ok((vec![edit], accepted))
    })
}

pub(crate) fn replace_many<B: NativeBackend + ?Sized>(
    backend: &B,
    pairs: &[(&[u8], &[u8])],
) -> io::Result<()> {
    let final_values: std::collections::BTreeMap<_, _> = pairs.iter().copied().collect();
    let keys: Vec<_> = final_values.keys().copied().collect();
    transaction(backend, &keys, |_| {
        Ok((
            final_values
                .values()
                .map(|value| Change::set(value.to_vec()).into())
                .collect(),
            (),
        ))
    })
}
