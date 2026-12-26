//! Numeric database selection over one physical keyspace and one persistence contract.
use crate::native::{Native, NativeBackend};
use crate::time::{Duration, Instant};
use crate::{Change, EntryRef};
use smallvec::SmallVec;
use std::io;

/// A sparse database identifier. Selecting an identifier never allocates a database.
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub struct DatabaseId(pub u64);

impl DatabaseId {
    /// Ordinary keys in DB 0 are already in physical form. Escape the reserved
    /// prefix even in DB 0 so that every binary key remains representable.
    #[inline]
    pub fn is_unprefixed(self, key: &[u8]) -> bool {
        self.0 == 0 && key.first() != Some(&0xff)
    }

    /// The fixed-width id keeps key order within a database. An escaped key
    /// with an ordinary short name fits on the stack.
    #[inline]
    pub fn with_key<R>(self, key: &[u8], use_key: impl FnOnce(&[u8]) -> R) -> R {
        if self.is_unprefixed(key) {
            return use_key(key);
        }
        let mut use_key = Some(use_key);
        let mut out = None;
        with_prefixed_key(self.0, key, &mut |physical| {
            out = Some(use_key.take().unwrap()(physical));
        });
        out.unwrap()
    }
    /// Translate an atomic multi-key operation while preserving argument order and repeats.
    #[inline]
    pub fn with_keys<R>(self, keys: &[&[u8]], apply: impl FnOnce(&[&[u8]]) -> R) -> R {
        if self.0 == 0 && keys.iter().all(|key| key.first() != Some(&0xff)) {
            return apply(keys);
        }
        let mut apply = Some(apply);
        let mut out = None;
        with_prefixed_keys(self, keys, &mut |views| {
            out = Some(apply.take().unwrap()(views));
        });
        out.unwrap()
    }

    /// Decode a key from the shared physical namespace only if it belongs to this DB.
    #[doc(hidden)]
    pub fn logical_key(self, physical: &[u8]) -> Option<&[u8]> {
        if physical.first() != Some(&0xff) {
            return (self.0 == 0).then_some(physical);
        }
        let tail = physical.get(1..)?;
        let (id, key) = tail.split_first_chunk::<8>()?;
        (u64::from_be_bytes(*id) == self.0).then_some(key)
    }

    #[inline]
    pub fn with_pairs<R>(
        self,
        entries: &[(&[u8], &[u8])],
        apply: impl FnOnce(&[(&[u8], &[u8])]) -> R,
    ) -> R {
        if entries.iter().all(|(key, _)| self.is_unprefixed(key)) {
            return apply(entries);
        }
        let mut apply = Some(apply);
        let mut out = None;
        with_prefixed_pairs(self, entries, &mut |pairs| {
            out = Some(apply.take().unwrap()(pairs));
        });
        out.unwrap()
    }
}

#[cold]
#[inline(never)]
fn with_prefixed_key(id: u64, key: &[u8], use_key: &mut dyn FnMut(&[u8])) {
    let mut prefix = [0xff; 9];
    prefix[1..].copy_from_slice(&id.to_be_bytes());
    let mut inline = [0; 64];
    if let Some(target) = inline.get_mut(..prefix.len() + key.len()) {
        let (head, tail) = target.split_at_mut(prefix.len());
        head.copy_from_slice(&prefix);
        tail.copy_from_slice(key);
        use_key(target);
    } else {
        let mut physical = Vec::with_capacity(prefix.len() + key.len());
        physical.extend_from_slice(&prefix);
        physical.extend_from_slice(key);
        use_key(&physical);
    }
}

#[cold]
#[inline(never)]
fn with_prefixed_keys(id: DatabaseId, keys: &[&[u8]], apply: &mut dyn FnMut(&[&[u8]])) {
    // Common pairs fit inline. Reserve once for longer translated keys;
    // unescaped DB 0 keys keep borrowing the caller's input.
    let capacity = keys
        .iter()
        .filter(|key| !id.is_unprefixed(key))
        .map(|key| 9 + key.len())
        .sum();
    let mut names = SmallVec::<[u8; 128]>::with_capacity(capacity);
    for key in keys.iter().filter(|key| !id.is_unprefixed(key)) {
        names.push(0xff);
        names.extend_from_slice(&id.0.to_be_bytes());
        names.extend_from_slice(key);
    }
    let mut remaining = names.as_slice();
    let views: SmallVec<[&[u8]; 8]> = keys
        .iter()
        .map(|key| {
            if id.is_unprefixed(key) {
                *key
            } else {
                let (name, tail) = remaining.split_at(9 + key.len());
                remaining = tail;
                name
            }
        })
        .collect();
    apply(&views);
}

type PrefixedPairsVisit<'a> = dyn FnMut(&[(&[u8], &[u8])]) + 'a;

#[cold]
#[inline(never)]
fn with_prefixed_pairs(
    id: DatabaseId,
    entries: &[(&[u8], &[u8])],
    apply: &mut PrefixedPairsVisit<'_>,
) {
    let keys: SmallVec<[&[u8]; 8]> = entries.iter().map(|p| p.0).collect();
    with_prefixed_keys(id, &keys, &mut |physical| {
        let pairs: SmallVec<[_; 8]> = physical
            .iter()
            .zip(entries)
            .map(|(key, (_, val))| (*key, *val))
            .collect();
        apply(&pairs);
    });
}

/// A view of an existing backend. All databases share its shards, WAL and checkpoints.
#[derive(Clone)]
pub struct Keyspace<B> {
    backend: B,
    id: DatabaseId,
}

impl<B: NativeBackend> Keyspace<B> {
    pub fn select(backend: B, id: u64) -> Native<Self> {
        Native::new(Self {
            backend,
            id: DatabaseId(id),
        })
    }
}

impl<B: NativeBackend + Clone> Keyspace<B> {
    pub(crate) fn sibling(&self, id: u64) -> Native<Self> {
        Self::select(self.backend.clone(), id)
    }
}

impl<B: NativeBackend> NativeBackend for Keyspace<B> {
    fn native_opaque_search_catalog(&self) -> bool {
        self.backend.native_opaque_search_catalog()
    }
    fn native_memory(&self) -> Option<&dyn crate::MemoryIntrospection> {
        self.backend.native_memory()
    }
    fn native_bitmap_roaring(&self) -> bool {
        self.backend.native_bitmap_roaring()
    }
    fn native_array_config(&self) -> crate::native::ArrayConfig {
        self.backend.native_array_config()
    }
    fn native_stream_config(&self) -> crate::native::StreamConfig {
        self.backend.native_stream_config()
    }
    fn native_indexed_rename<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.id
            .with_keys(keys, |keys| self.backend.native_indexed_rename(keys, run))
    }
    fn native_update_borrowed<'a, R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        self.id
            .with_key(key, |key| self.backend.native_update_borrowed(key, edit))
    }
    fn native_indexed_transaction<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.id.with_keys(keys, |keys| {
            self.backend.native_indexed_transaction(keys, run)
        })
    }
    fn native_indexed_update<R>(
        &self,
        key: &[u8],
        intent: crate::native::WriteIntent<'_>,
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.id.with_key(key, |key| {
            self.backend.native_indexed_update(key, intent, edit)
        })
    }
    fn native_note_subexpiry(&self, key: &[u8]) {
        self.id
            .with_key(key, |key| self.backend.native_note_subexpiry(key));
    }
    fn native_sweep_subexpiry(&self, budget: usize) -> io::Result<usize> {
        self.backend.native_sweep_subexpiry(budget)
    }
    fn native_sweep_expired(&self, budget: usize) -> io::Result<()> {
        self.backend.native_sweep_expired(budget)
    }
    fn native_set_active_expiry(&self, enabled: bool) {
        self.backend.native_set_active_expiry(enabled);
    }
    fn native_active_expiry_enabled(&self) -> bool {
        self.backend.native_active_expiry_enabled()
    }
    #[cfg(feature = "replication")]
    fn native_set_replica_mode(&self, replica: bool) {
        self.backend.native_set_replica_mode(replica);
    }
    #[cfg(feature = "key-watch")]
    fn native_observe_keys(&self, observer: &std::sync::Arc<crate::KeyObserver>) -> io::Result<()> {
        self.backend.native_observe_keys(observer)
    }
    fn native_set_expiry_pause(&self, until: u64) {
        self.backend.native_set_expiry_pause(until);
    }
    fn native_lazy_expiry_enabled(&self) -> bool {
        self.backend.native_lazy_expiry_enabled()
    }
    fn native_time_instant(&self) -> Instant {
        self.backend.native_time_instant()
    }
    fn native_expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<bool>,
    ) -> io::Result<bool> {
        self.id
            .with_key(key, |key| self.backend.native_expire_if(key, at, accept))
    }
    fn native_time_millis(&self) -> u64 {
        self.backend.native_time_millis()
    }
    fn native_entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.id
            .with_key(key, |key| self.backend.native_entry(key, read))
    }
    fn native_transaction<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.id
            .with_keys(keys, |keys| self.backend.native_transaction(keys, edit))
    }
    fn native_transaction_lookup<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            &dyn Fn(usize) -> bool,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.id.with_keys(keys, |physical| {
            self.backend.native_transaction_lookup(physical, edit)
        })
    }
    #[cfg(feature = "search")]
    fn native_transaction_observed<R>(
        &self,
        keys: &[&[u8]],
        observed_index: usize,
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            bool,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.id.with_keys(keys, |keys| {
            self.backend
                .native_transaction_observed(keys, observed_index, edit)
        })
    }
    fn native_transaction_with_publish<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.id.with_keys(keys, |keys| {
            self.backend
                .native_transaction_with_publish(keys, edit, published)
        })
    }
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.id.with_keys(keys, |physical| {
            self.backend.native_read_many(physical, read)
        })
    }
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        self.id
            .with_pairs(pairs, |physical| self.backend.native_put_many(physical))
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.id.with_key(key, |key| self.backend.native_ttl(key))
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.id
            .with_key(key, |key| self.backend.native_expire(key, at))
    }
    fn native_read<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.id
            .with_key(key, |key| self.backend.native_read(key, read))
    }
    fn native_update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.id
            .with_key(key, |key| self.backend.native_update(key, edit))
    }
    fn native_indexed_byte_edit<R>(
        &self,
        key: &[u8],
        intent: crate::native::WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(crate::ByteEdit, R)>,
    ) -> io::Result<R> {
        self.id.with_key(key, |key| {
            self.backend.native_indexed_byte_edit(key, intent, prepare)
        })
    }
    fn native_byte_edit<R>(
        &self,
        key: &[u8],
        intent: crate::native::WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(crate::ByteEdit, R)>,
    ) -> io::Result<R> {
        self.id.with_key(key, |key| {
            self.backend.native_byte_edit(key, intent, prepare)
        })
    }
    fn native_put(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
        self.id
            .with_key(key, |key| self.backend.native_put(key, value))
    }
}
