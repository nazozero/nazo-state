//! Redis-style operations on the same byte engine used for strings and typed views.
//!
//! A collection occupies one physical key. Its kind, size and packed elements
//! commit together, so expiry, deletion, snapshots and crash recovery need no
//! secondary namespace or side table. Scalar lookups borrow the raw payload.
use crate::{ByteStore, Change, EntryRef};
use std::{
    borrow::Cow,
    io,
    sync::Arc,
    time::{Duration, Instant},
};

#[cfg(all(
    test,
    feature = "persistence",
    target_os = "linux",
    not(feature = "search")
))]
pub(crate) mod admission_test_hook;
mod array;
mod bitmap;
#[cfg(all(test, not(feature = "search")))]
pub(crate) mod reduced_search_tests;
#[cfg(all(test, feature = "search"))]
mod search_schema_contract_tests;
pub(crate) use array::ArraySettings;
pub use array::{ArrayConfig, ArrayEntries, ArraySliceStatistics, ArrayView, encode_array};
mod number;
pub use bitmap::{
    BitAction, BitField, BitOverflow, BitRange, BitmapView, bitmap_from_portable, bitmap_operation,
};
pub use number::{FloatText, LongDouble, format_float, parse_float};
pub(crate) mod field_expiry;
mod geo;
#[doc(hidden)]
pub use field_expiry::{has_subexpiry, note_subexpiry_edit};
pub use geo::GeoPoint;
mod hash;
pub use hash::HashFieldset;
pub use hash::expiry::{
    HashCondition, HashDeadline, HashExpireCondition, encode_hash_expirations, expire_hash_fields,
    hash_field_deadline, hash_next_expiration, hash_value_alive, visit_hash_fields,
};
mod hyperloglog;
pub use hyperloglog::HyperLogLog;
#[cfg(feature = "json")]
mod json;
#[cfg(feature = "json")]
pub use json::{
    DocumentPath, JsonEdit, JsonFloatHint, JsonFormat, JsonSelection, JsonSetMode, json_from_cbor,
    json_from_document, json_mset_changes, json_mset_observed_changes, json_read_serialized,
    json_to_cbor, json_write,
};
#[cfg(not(feature = "search"))]
#[doc(hidden)]
pub mod admission;
mod list;
mod metadata;
mod ordered;
mod packed;
#[cfg(feature = "probabilistic")]
pub mod probabilistic;
#[cfg(feature = "persistence")]
mod published;
#[cfg(feature = "search")]
pub mod search;
mod search_format;
mod set;
pub use set::expiry::{
    SetCondition, SetDeadline, SetExpireCondition, SetOperation, combine_set_values,
    encode_set_expirations, expire_set_members, set_expirations, set_members_at,
    set_next_expiration, visit_set_members,
};
pub use set::{encode_set, set_members};
mod suggest;
pub use suggest::{Suggestion, SuggestionQuery, encode_suggestions, visit_suggestions};
mod snapshot;
mod sort;
mod sorted_set;
pub use sort::{SortOptions, SortResult, sort_changes};
pub use sorted_set::{
    SortedSetPop, ZAddOptions, ZMoveCondition, ZMoveSelection, encode_sorted_set,
    sorted_set_members, sorted_set_rows,
};
mod increment;
mod stream;
pub use stream::StreamConfig;
pub(crate) use stream::config::StreamSettings;
pub use stream::persistence as stream_snapshot;
mod string;
pub use increment::{Increment, IncrementExpiry, IncrementOptions, IncrementReply};
mod lcs;
pub use lcs::{LcsMatch, LcsOptions, LcsResult, lcs_strings, longest_common_subsequence};
#[cfg(feature = "timeseries")]
pub mod timeseries;
/// Shared dimension bound for vector sets and Search vector fields.
pub const MAX_VECTOR_DIMENSIONS: usize = 65536;
#[cfg(feature = "vector")]
mod vector;
pub use stream::{
    PendingEntry, PendingRange, PendingSummary, StreamAddOptions, StreamAutoClaim, StreamClaim,
    StreamClaimOptions, StreamClaimPage, StreamClaimTime, StreamConsumerInfo, StreamDeletePolicy,
    StreamDelivery, StreamEntry, StreamFields, StreamFieldsRef, StreamFullConsumer,
    StreamFullGroup, StreamFullGroups, StreamFullInfo, StreamFullPending, StreamGroupInfo,
    StreamInfo, StreamNackMode, StreamProducer, StreamProducerInfo, StreamRange, StreamRead,
    StreamRecords, StreamThreshold, StreamTrim,
};
pub use string::counter_value;
#[cfg(feature = "vector")]
pub use vector::{
    Quantization, VectorAdd, VectorFilter, VectorHit, VectorInfo, VectorNeighbors, VectorQuery,
    VectorRaw, VectorSearch, VectorSnapshot, VectorSnapshotConfig, VectorSnapshotNode,
    encode_vector_snapshot,
};

/// Fields named by a native mutation, used by secondary indexes to distinguish
/// equal indexed-field writes from changes to an unrelated field.
#[derive(Clone, Copy)]
pub enum WriteIntent<'a> {
    All,
    /// The callback keeps an existing value's logical type, or deletes it.
    /// A missing value may be created, but must still use index admission so
    /// an expired former document's postings are removed atomically.
    PreserveType,
    HashFields(&'a [&'a [u8]]),
    HashPairs(&'a [(&'a [u8], &'a [u8])]),
}

impl WriteIntent<'_> {
    #[doc(hidden)]
    pub fn non_document(self, entry: Option<EntryRef<'_, [u8]>>) -> bool {
        matches!(self, Self::PreserveType)
            && entry.is_some_and(|row| {
                value_type(row.value).is_ok_and(|kind| !matches!(kind, "hash" | "ReJSON-RL"))
            })
    }
}

/// Physical reads, updates and atomic batches supplied by an engine or logical database.
pub trait NativeBackend {
    #[cfg(not(feature = "search"))]
    #[doc(hidden)]
    fn native_admission_cache(&self) -> Option<&admission::Cache> {
        None
    }
    #[cfg(not(feature = "search"))]
    #[doc(hidden)]
    fn native_admission_scope<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        self.native_admission_scope_with_publish(run, || {})
    }
    #[cfg(not(feature = "search"))]
    #[doc(hidden)]
    fn native_admission_scope_with_publish<R>(
        &self,
        _run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        _published: impl FnOnce(),
    ) -> io::Result<R> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "atomic native capability admission",
        ))
    }
    #[cfg(not(feature = "search"))]
    #[doc(hidden)]
    fn native_unindexed_update<R>(
        &self,
        _key: &[u8],
        _edit: impl FnOnce(Option<EntryRef<'_, [u8]>>, bool) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "native physical update",
        ))
    }
    #[cfg(not(feature = "search"))]
    #[doc(hidden)]
    fn native_unindexed_transaction<R>(
        &self,
        _keys: &[&[u8]],
        _edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "native physical transaction",
        ))
    }
    #[cfg(not(feature = "search"))]
    #[doc(hidden)]
    fn native_unindexed_transaction_with_publish<R>(
        &self,
        _keys: &[&[u8]],
        _edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        _published: impl FnOnce(),
    ) -> io::Result<R> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "native physical publication",
        ))
    }
    #[cfg(not(feature = "search"))]
    #[doc(hidden)]
    fn native_unindexed_transaction_lookup<R>(
        &self,
        _keys: &[&[u8]],
        _edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            &dyn Fn(usize) -> bool,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "native physical lookup",
        ))
    }
    #[cfg(not(feature = "search"))]
    #[doc(hidden)]
    fn native_unindexed_byte_edit<R>(
        &self,
        _key: &[u8],
        _intent: WriteIntent<'_>,
        _prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(crate::ByteEdit, R)>,
    ) -> io::Result<R> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "native physical byte edit",
        ))
    }
    fn native_memory(&self) -> Option<&dyn crate::MemoryIntrospection> {
        None
    }
    fn native_bitmap_roaring(&self) -> bool {
        false
    }
    fn native_array_config(&self) -> ArrayConfig {
        ArrayConfig::default()
    }
    fn native_stream_config(&self) -> StreamConfig {
        StreamConfig::default()
    }
    fn native_indexed_rename<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        #[cfg(feature = "search")]
        {
            search::order::rename(self, keys, run)
        }
        #[cfg(not(feature = "search"))]
        {
            self.native_transaction(keys, run)
        }
    }
    #[cfg(feature = "search")]
    fn native_update_borrowed<'a, R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        self.native_update(key, |entry| {
            let (change, result) = edit(entry);
            (search::order::owned(change), result)
        })
    }
    fn native_indexed_transaction<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        #[cfg(feature = "search")]
        {
            search::order::transaction(self, keys, run)
        }
        #[cfg(not(feature = "search"))]
        {
            self.native_transaction(keys, run)
        }
    }
    #[cfg(feature = "search")]
    fn native_search_cache(&self) -> Option<&search::order::Cache> {
        None
    }
    #[cfg(feature = "search")]
    fn native_search_scope<R>(
        &self,
        _run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "atomic search metadata",
        ))
    }
    fn native_indexed_update<R>(
        &self,
        key: &[u8],
        intent: WriteIntent<'_>,
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        #[cfg(feature = "search")]
        {
            search::order::update(self, key, intent, edit)
        }
        #[cfg(not(feature = "search"))]
        {
            let _ = intent;
            self.native_update(key, edit)
        }
    }
    fn native_note_subexpiry(&self, _key: &[u8]) {}
    fn native_sweep_subexpiry(&self, _budget: usize) -> io::Result<usize> {
        Ok(0)
    }
    fn native_sweep_expired(&self, budget: usize) -> io::Result<()> {
        self.native_sweep_subexpiry(budget).map(drop)
    }
    fn native_set_active_expiry(&self, _enabled: bool) {}
    fn native_active_expiry_enabled(&self) -> bool {
        true
    }
    fn native_set_replica_mode(&self, _replica: bool) {}
    #[cfg(feature = "key-watch")]
    fn native_observe_keys(&self, _observer: &Arc<crate::KeyObserver>) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "key publication observers",
        ))
    }
    fn native_set_expiry_pause(&self, _until: u64) {}
    fn native_lazy_expiry_enabled(&self) -> bool {
        true
    }
    fn native_time_instant(&self) -> Instant {
        Instant::now()
    }
    fn native_time_millis(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    }
    fn native_entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.native_update(key, |entry| (Change::Keep, read(entry)))
    }
    fn native_transaction<R>(
        &self,
        _keys: &[&[u8]],
        _edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "atomic native operation",
        ))
    }
    /// Borrow declared rows without reclaiming them merely because they were
    /// declared. The caller observes each business lookup and returns explicit
    /// edits for any expired rows it actually visited. A generic transaction
    /// may eagerly reclaim declared rows, so backends must opt into this
    /// stronger lookup contract. The default rejects before invoking either
    /// the transaction or the callback.
    fn native_transaction_lookup<R>(
        &self,
        _keys: &[&[u8]],
        _edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            &dyn Fn(usize) -> bool,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "atomic native lookup observation",
        ))
    }
    /// Borrow the declared keys and observe physical expiry of one business
    /// key under the same guards. Observation alone does not reclaim a row;
    /// the callback chooses the edits, including any dependent index metadata.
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
        observed_transaction_scope(self, keys, observed_index, edit)
    }
    /// Commit and notify while the affected shard guards are still held.
    /// Backends with an incompatible publication contract must reject this
    /// operation before executing either callback.
    fn native_transaction_with_publish<R>(
        &self,
        _keys: &[&[u8]],
        _edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        _published: impl FnOnce(),
    ) -> io::Result<R> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "atomic publication notification",
        ))
    }
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R>;
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()>;
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>>;
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool>;
    fn native_expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<bool>,
    ) -> io::Result<bool> {
        self.native_update(key, |entry| match accept(entry) {
            Ok(true) if entry.is_some() => (
                Change::Put {
                    value: entry.unwrap().value.to_vec(),
                    expires_at: at,
                },
                Ok(true),
            ),
            Ok(_) => (Change::Keep, Ok(false)),
            Err(error) => (Change::Keep, Err(error)),
        })?
    }
    fn native_read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R>;
    fn native_update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R>;
    /// Retain the document-index admission barrier for prepared byte edits.
    /// Unindexed keys use the delta path; a matching source or catalog race
    /// falls back to the existing atomic source-and-postings update.
    fn native_indexed_byte_edit<R>(
        &self,
        key: &[u8],
        intent: WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(crate::ByteEdit, R)>,
    ) -> io::Result<R> {
        #[cfg(feature = "search")]
        {
            let Some(cache) = self.native_search_cache() else {
                return self.native_byte_edit(key, intent, prepare);
            };
            let generation = cache.generation();
            let mut prepare = Some(prepare);
            if !cache.matches(key) || matches!(intent, WriteIntent::PreserveType) {
                let attempt = self.native_byte_edit(key, intent, |entry| {
                    if !intent.non_document(entry)
                        && (cache.generation() != generation
                            || (generation != 0 && cache.matches(key)))
                    {
                        return Err(io::ErrorKind::WouldBlock.into());
                    }
                    prepare.take().unwrap()(entry)
                });
                match attempt {
                    Err(error)
                        if error.kind() == io::ErrorKind::WouldBlock && prepare.is_some() => {}
                    result => return result,
                }
            }
            self.native_indexed_update(key, intent, |entry| {
                match prepare.take().unwrap()(entry)
                    .and_then(|(edit, result)| Ok((edit.into_change(entry)?, result)))
                {
                    Ok((change, result)) => (change, Ok(result)),
                    Err(error) => (Change::Keep, Err(error)),
                }
            })?
        }
        #[cfg(not(feature = "search"))]
        self.native_byte_edit(key, intent, prepare)
    }
    /// Prepared byte edits for types without document secondary indexes.
    /// Backends may safely stage a full private value as their fallback.
    fn native_byte_edit<R>(
        &self,
        key: &[u8],
        _intent: WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(crate::ByteEdit, R)>,
    ) -> io::Result<R> {
        self.native_update(key, |entry| {
            match prepare(entry).and_then(|(edit, result)| Ok((edit.into_change(entry)?, result))) {
                Ok((change, result)) => (change, Ok(result)),
                Err(error) => (Change::Keep, Err(error)),
            }
        })?
    }
    fn native_put(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
        self.native_indexed_update(key, WriteIntent::All, |_| (Change::set(value.to_vec()), ()))
    }
}

macro_rules! forward_backend {
    ($ty:ty) => {
        impl<B: NativeBackend + ?Sized> NativeBackend for $ty {
            fn native_memory(&self)->Option<&dyn crate::MemoryIntrospection>{(**self).native_memory()}
            fn native_bitmap_roaring(&self) -> bool {
                (**self).native_bitmap_roaring()
            }
            fn native_array_config(&self) -> ArrayConfig {
                (**self).native_array_config()
            }
            fn native_stream_config(&self) -> StreamConfig {
                (**self).native_stream_config()
            }
            fn native_indexed_rename<R>(
                &self,
                keys: &[&[u8]],
                run: impl FnOnce(
                    &[Option<EntryRef<'_, [u8]>>],
                ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
            ) -> io::Result<R> {
                (**self).native_indexed_rename(keys, run)
            }
            #[cfg(feature = "search")]
            fn native_update_borrowed<'a, R>(
                &self,
                key: &[u8],
                edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
            ) -> io::Result<R> {
                (**self).native_update_borrowed(key, edit)
            }
            fn native_indexed_transaction<R>(
                &self,
                keys: &[&[u8]],
                run: impl FnOnce(
                    &[Option<EntryRef<'_, [u8]>>],
                ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
            ) -> io::Result<R> {
                (**self).native_indexed_transaction(keys, run)
            }
            #[cfg(feature = "search")]
            fn native_search_cache(&self) -> Option<&search::order::Cache> {
                (**self).native_search_cache()
            }
            #[cfg(feature = "search")]
            fn native_search_scope<R>(
                &self,
                run: impl FnOnce(
                    &dyn crate::TransactionRead,
                ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
            ) -> io::Result<R> {
                (**self).native_search_scope(run)
            }
            fn native_indexed_update<R>(
                &self,
                key: &[u8],
                intent: WriteIntent<'_>,
                edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
            ) -> io::Result<R> {
                (**self).native_indexed_update(key, intent, edit)
            }
            fn native_note_subexpiry(&self, key: &[u8]) {
                (**self).native_note_subexpiry(key);
            }
            fn native_sweep_subexpiry(&self, budget: usize) -> io::Result<usize> {
                (**self).native_sweep_subexpiry(budget)
            }
            fn native_sweep_expired(&self, budget: usize) -> io::Result<()> {
                (**self).native_sweep_expired(budget)
            }
            fn native_set_active_expiry(&self, enabled: bool) {
                (**self).native_set_active_expiry(enabled);
            }
            fn native_active_expiry_enabled(&self) -> bool {
                (**self).native_active_expiry_enabled()
            }
            fn native_set_replica_mode(&self, replica: bool) {
                (**self).native_set_replica_mode(replica);
            }
            #[cfg(feature = "key-watch")]
            fn native_observe_keys(&self, observer: &Arc<crate::KeyObserver>) -> io::Result<()> {
                (**self).native_observe_keys(observer)
            }
            fn native_set_expiry_pause(&self, until: u64) {
                (**self).native_set_expiry_pause(until);
            }
            fn native_lazy_expiry_enabled(&self) -> bool {
                (**self).native_lazy_expiry_enabled()
            }
            fn native_time_instant(&self) -> Instant {
                (**self).native_time_instant()
            }
            fn native_time_millis(&self) -> u64 {
                (**self).native_time_millis()
            }
            fn native_entry<R>(
                &self,
                key: &[u8],
                read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
            ) -> io::Result<R> {
                (**self).native_entry(key, read)
            }
            fn native_transaction<R>(
                &self,
                keys: &[&[u8]],
                edit: impl FnOnce(
                    &[Option<EntryRef<'_, [u8]>>],
                ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
            ) -> io::Result<R> {
                (**self).native_transaction(keys, edit)
            }
            fn native_transaction_lookup<R>(
                &self,
                keys: &[&[u8]],
                edit: impl FnOnce(
                    &[Option<EntryRef<'_, [u8]>>],
                    &dyn Fn(usize) -> bool,
                ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
            ) -> io::Result<R> {
                (**self).native_transaction_lookup(keys, edit)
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
                (**self).native_transaction_observed(keys, observed_index, edit)
            }
            fn native_transaction_with_publish<R>(
                &self,
                keys: &[&[u8]],
                edit: impl FnOnce(
                    &[Option<EntryRef<'_, [u8]>>],
                ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
                published: impl FnOnce(),
            ) -> io::Result<R> {
                (**self).native_transaction_with_publish(keys, edit, published)
            }
            fn native_read_many<R>(
                &self,
                keys: &[&[u8]],
                read: impl FnOnce(&[Option<&[u8]>]) -> R,
            ) -> io::Result<R> {
                (**self).native_read_many(keys, read)
            }
            fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
                (**self).native_put_many(pairs)
            }
            fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
                (**self).native_ttl(key)
            }
            fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
                (**self).native_expire(key, at)
            }
            fn native_expire_if(
                &self,
                key: &[u8],
                at: Option<Instant>,
                accept: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<bool>,
            ) -> io::Result<bool> {
                (**self).native_expire_if(key, at, accept)
            }
            fn native_read<R>(
                &self,
                key: &[u8],
                f: impl FnOnce(Option<&[u8]>) -> R,
            ) -> io::Result<R> {
                (**self).native_read(key, f)
            }
            fn native_update<R>(
                &self,
                key: &[u8],
                f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
            ) -> io::Result<R> {
                (**self).native_update(key, f)
            }
            fn native_indexed_byte_edit<R>(
                &self,
                key: &[u8],
                intent: WriteIntent<'_>,
                prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(crate::ByteEdit, R)>,
            ) -> io::Result<R> { (**self).native_indexed_byte_edit(key, intent, prepare) }
            fn native_byte_edit<R>(
                &self,
                key: &[u8],
                intent: WriteIntent<'_>,
                prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(crate::ByteEdit, R)>,
            ) -> io::Result<R> {
                (**self).native_byte_edit(key, intent, prepare)
            }
            fn native_put(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
                (**self).native_put(key, value)
            }
        }
    };
}
forward_backend!(&B);
forward_backend!(Arc<B>);

// Called only after an actual native business lookup, under the original
// guard. The durable backend journals this deletion before publication.
fn expire_noop<W>(change: Change<W>, expired: bool) -> Change<W> {
    if expired && matches!(change, Change::Keep) {
        Change::Delete
    } else {
        change
    }
}

#[cfg(feature = "search")]
fn observed_position(keys: &[&[u8]], index: usize) -> io::Result<()> {
    if index >= keys.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "observed transaction key index out of bounds",
        ));
    }
    Ok(())
}

// Large index plans can put their source beyond the core's 64-bit expiry mask.
// Keep observation and every metadata edit in one scope instead of truncating
// that position or performing a second, unlocked lookup.
#[cfg(feature = "search")]
fn observed_transaction_scope<B: NativeBackend + ?Sized, R>(
    backend: &B,
    keys: &[&[u8]],
    observed_index: usize,
    edit: impl FnOnce(
        &[Option<EntryRef<'_, [u8]>>],
        bool,
    ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
) -> io::Result<R> {
    observed_position(keys, observed_index)?;
    let distinct: std::collections::BTreeSet<_> = keys.iter().copied().collect();
    if distinct.len() != keys.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            crate::DuplicateKey,
        ));
    }
    backend.native_search_scope(|read| {
        let (source, expired) = read.observed_entry(keys[observed_index]);
        let entries: Vec<_> = keys
            .iter()
            .enumerate()
            .map(|(i, key)| {
                if i == observed_index {
                    source
                } else {
                    read.entry(key)
                }
            })
            .collect();
        let (edits, result) = edit(&entries, expired)?;
        crate::TransactionEdit::validate(&edits, &entries)?;
        let edits = keys
            .iter()
            .zip(edits)
            .filter_map(|(key, edit)| {
                note_subexpiry_edit(backend, key, &edit);
                (!matches!(edit, crate::TransactionEdit::Value(Change::Keep)))
                    .then(|| (key.to_vec(), edit))
            })
            .collect();
        Ok((edits, result))
    })
}

impl NativeBackend for ByteStore {
    #[cfg(not(feature = "search"))]
    fn native_admission_cache(&self) -> Option<&admission::Cache> {
        Some(self.admission_cache())
    }
    #[cfg(not(feature = "search"))]
    fn native_admission_scope_with_publish<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.transaction_scope_with_publish(run, published)
    }

    fn native_memory(&self) -> Option<&dyn crate::MemoryIntrospection> {
        Some(self)
    }
    fn native_bitmap_roaring(&self) -> bool {
        self.bitmap_roaring()
    }
    fn native_array_config(&self) -> ArrayConfig {
        self.array_config()
    }
    fn native_stream_config(&self) -> StreamConfig {
        self.stream_config()
    }
    #[cfg(feature = "search")]
    fn native_update_borrowed<'a, R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        self.update_observed_borrowed(key, |entry, expired| {
            let (change, result) = edit(entry);
            let change = expire_noop(change, expired && self.native_lazy_expiry_enabled());
            if let Change::Put { value, .. } = &change
                && has_subexpiry(value)
            {
                self.native_note_subexpiry(key);
            }
            (change, result)
        })
    }
    #[cfg(feature = "search")]
    fn native_search_cache(&self) -> Option<&search::order::Cache> {
        Some(self.search_cache())
    }
    #[cfg(feature = "search")]
    fn native_search_scope<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        self.transaction_scope(run)
    }
    fn native_note_subexpiry(&self, key: &[u8]) {
        self.note_subexpiry(key);
    }
    fn native_sweep_subexpiry(&self, budget: usize) -> io::Result<usize> {
        self.sweep_native_expiry(self, budget)
    }
    fn native_sweep_expired(&self, budget: usize) -> io::Result<()> {
        self.sweep_native_expiry_with(self, budget, || self.sweep())
            .map(drop)
    }
    fn native_set_active_expiry(&self, enabled: bool) {
        self.set_active_expiry(enabled);
    }
    fn native_active_expiry_enabled(&self) -> bool {
        self.active_expiry_enabled()
    }
    fn native_set_replica_mode(&self, replica: bool) {
        self.set_replica_mode(replica);
    }
    #[cfg(feature = "key-watch")]
    fn native_observe_keys(&self, observer: &Arc<crate::KeyObserver>) -> io::Result<()> {
        self.observe_keys(observer);
        Ok(())
    }
    fn native_set_expiry_pause(&self, until: u64) {
        self.set_expiry_pause(until);
    }
    fn native_lazy_expiry_enabled(&self) -> bool {
        self.lazy_expiry_enabled()
    }
    fn native_expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<bool>,
    ) -> io::Result<bool> {
        #[cfg(not(feature = "search"))]
        if admission::metadata(key) {
            return admission::expire_metadata(self, key, at, accept);
        }
        let edit = |rows: &[Option<EntryRef<'_, [u8]>>]| {
            let accepted = accept(rows[0])? && rows[0].is_some();
            let edit = if accepted && at.is_some_and(|at| at <= self.native_time_instant()) {
                Change::Delete.into()
            } else if accepted && rows[0].unwrap().expires_at != at {
                crate::TransactionEdit::Expiration(at)
            } else {
                Change::Keep.into()
            };
            Ok((vec![edit], accepted))
        };
        #[cfg(not(feature = "search"))]
        {
            // Expiry changes visibility without rewriting Search projections.
            self.native_unindexed_transaction(&[key], edit)
        }
        #[cfg(feature = "search")]
        {
            self.native_transaction(&[key], edit)
        }
    }
    fn native_entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        Ok(self.read_entry(key, read))
    }
    fn native_transaction<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            admission::transaction(self, keys, edit)
        }
        #[cfg(feature = "search")]
        {
            self.native_transaction_with_publish(keys, edit, || {})
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_transaction<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.native_unindexed_transaction_with_publish(keys, edit, || {})
    }
    fn native_transaction_lookup<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            &dyn Fn(usize) -> bool,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            admission::transaction_lookup(self, keys, edit)
        }
        #[cfg(feature = "search")]
        {
            let lazy_expiry = self.native_lazy_expiry_enabled();
            self.transaction_observed_with_publish(
                keys,
                |entries, expired| {
                    let (edits, result) = edit(entries, &|index| {
                        lazy_expiry
                            && 1u64
                                .checked_shl(index as u32)
                                .is_some_and(|mask| expired & mask != 0)
                    })?;
                    for (key, edit) in keys.iter().zip(&edits) {
                        note_subexpiry_edit(self, key, edit);
                    }
                    Ok((edits, result))
                },
                || {},
            )
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_transaction_lookup<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            &dyn Fn(usize) -> bool,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        let lazy_expiry = self.native_lazy_expiry_enabled();
        self.transaction_observed_with_publish(
            keys,
            |entries, expired| {
                let (edits, result) = edit(entries, &|index| {
                    lazy_expiry
                        && 1u64
                            .checked_shl(index as u32)
                            .is_some_and(|mask| expired & mask != 0)
                })?;
                for (key, edit) in keys.iter().zip(&edits) {
                    note_subexpiry_edit(self, key, edit);
                }
                Ok((edits, result))
            },
            || {},
        )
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
        observed_position(keys, observed_index)?;
        if keys.len() > crate::MAX_WRITE_KEYS || observed_index >= u64::BITS as usize {
            return observed_transaction_scope(self, keys, observed_index, edit);
        }
        self.transaction_observed_with_publish(
            keys,
            |entries, expired| {
                let (edits, result) = edit(entries, expired & (1u64 << observed_index) != 0)?;
                for (key, edit) in keys.iter().zip(&edits) {
                    note_subexpiry_edit(self, key, edit);
                }
                Ok((edits, result))
            },
            || {},
        )
    }
    fn native_transaction_with_publish<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            admission::transaction_with_publish::<false, _, _, _>(self, keys, edit, published)
        }
        #[cfg(feature = "search")]
        {
            if keys.len() == 1 && self.native_lazy_expiry_enabled() {
                return self.transaction_observed_with_publish(
                    keys,
                    |rows, expired| {
                        let (mut edits, result) = edit(rows)?;
                        if expired != 0
                            && let Some(edit) = edits.first_mut()
                            && matches!(
                                edit,
                                crate::TransactionEdit::Value(Change::Keep)
                                    | crate::TransactionEdit::Touch
                            )
                        {
                            *edit = Change::Delete.into();
                        }
                        for (key, edit) in keys.iter().zip(&edits) {
                            note_subexpiry_edit(self, key, edit);
                        }
                        Ok((edits, result))
                    },
                    published,
                );
            }
            self.transaction_edits_with_publish(
                keys,
                |rows| {
                    let (edits, result) = edit(rows)?;
                    for (key, edit) in keys.iter().zip(&edits) {
                        note_subexpiry_edit(self, key, edit);
                    }
                    Ok((edits, result))
                },
                published,
            )
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_transaction_with_publish<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        if keys.len() == 1 && self.native_lazy_expiry_enabled() {
            return self.transaction_observed_with_publish(
                keys,
                |rows, expired| {
                    let (mut edits, result) = edit(rows)?;
                    if expired != 0
                        && let Some(edit) = edits.first_mut()
                        && matches!(
                            edit,
                            crate::TransactionEdit::Value(Change::Keep)
                                | crate::TransactionEdit::Touch
                        )
                    {
                        *edit = Change::Delete.into();
                    }
                    for (key, edit) in keys.iter().zip(&edits) {
                        note_subexpiry_edit(self, key, edit);
                    }
                    Ok((edits, result))
                },
                published,
            );
        }
        self.transaction_edits_with_publish(
            keys,
            |rows| {
                let (edits, result) = edit(rows)?;
                for (key, edit) in keys.iter().zip(&edits) {
                    note_subexpiry_edit(self, key, edit);
                }
                Ok((edits, result))
            },
            published,
        )
    }
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.read_many_all(keys, read)
    }
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        #[cfg(feature = "search")]
        {
            self.replace_many_slice(pairs)
        }
        #[cfg(not(feature = "search"))]
        {
            if self.try_native_replace_many(pairs)? {
                Ok(())
            } else {
                admission::replace_many(self, pairs)
            }
        }
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        Ok(self.ttl(key))
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        #[cfg(not(feature = "search"))]
        if admission::metadata(key) {
            return admission::expire_metadata(self, key, at, |row| {
                Ok(row.is_some_and(|row| at.is_some() || row.expires_at.is_some()))
            });
        }
        self.expire_if(key, at, |old| at.is_some() || old.is_some())
    }
    fn native_read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        Ok(self.read(key, f))
    }
    fn native_update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            admission::update(self, key, f)
        }
        #[cfg(feature = "search")]
        {
            self.update_observed_encoded(key, |entry, expired| {
                let (change, result) = f(entry);
                let change = expire_noop(change, expired && self.native_lazy_expiry_enabled());
                if let Change::Put { value, .. } = &change
                    && has_subexpiry(value)
                {
                    self.native_note_subexpiry(key);
                }
                (change, result)
            })
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>, bool) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.update_observed_encoded(key, f)
    }
    fn native_byte_edit<R>(
        &self,
        key: &[u8],
        _intent: WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(crate::ByteEdit, R)>,
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            admission::byte_edit(self, key, _intent, prepare)
        }
        #[cfg(feature = "search")]
        {
            self.edit_bytes_after(
                key,
                |entry, expired| {
                    let (mut edit, result) = prepare(entry)?;
                    if expired
                        && self.native_lazy_expiry_enabled()
                        && matches!(edit, crate::ByteEdit::Value(Change::Keep))
                    {
                        edit = Change::Delete.into();
                    }
                    Ok((edit, result))
                },
                |_, _| Ok(()),
            )
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_byte_edit<R>(
        &self,
        key: &[u8],
        _intent: WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(crate::ByteEdit, R)>,
    ) -> io::Result<R> {
        self.edit_bytes_after(
            key,
            |entry, expired| {
                let (mut edit, result) = prepare(entry)?;
                if expired
                    && self.native_lazy_expiry_enabled()
                    && matches!(edit, crate::ByteEdit::Value(Change::Keep))
                {
                    edit = Change::Delete.into();
                }
                Ok((edit, result))
            },
            |_, _| Ok(()),
        )
    }
    fn native_put(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
        #[cfg(feature = "search")]
        {
            search::order::borrowed_update(self, key, |_| (Change::set(value), ()))
        }
        #[cfg(not(feature = "search"))]
        {
            if self.try_native_put(key, value)? {
                Ok(())
            } else {
                admission::update(self, key, |_| (Change::set(value.to_vec()), ()))
            }
        }
    }
}

#[cfg(feature = "persistence")]
impl<const SYNC: bool> NativeBackend for crate::PersistentStore<SYNC> {
    #[cfg(not(feature = "search"))]
    fn native_admission_cache(&self) -> Option<&admission::Cache> {
        Some(self.admission_cache())
    }
    #[cfg(not(feature = "search"))]
    fn native_admission_scope_with_publish<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.transaction_scope_with_publish(run, published)
    }

    fn native_memory(&self) -> Option<&dyn crate::MemoryIntrospection> {
        Some(self)
    }
    fn native_bitmap_roaring(&self) -> bool {
        self.bitmap_roaring()
    }
    fn native_array_config(&self) -> ArrayConfig {
        self.array_config()
    }
    fn native_stream_config(&self) -> StreamConfig {
        self.stream_config()
    }
    #[cfg(feature = "search")]
    fn native_update_borrowed<'a, R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        self.update_observed_borrowed(key, |entry, expired| {
            let (change, result) = edit(entry);
            let change = expire_noop(change, expired && self.native_lazy_expiry_enabled());
            if let Change::Put { value, .. } = &change
                && has_subexpiry(value)
            {
                self.native_note_subexpiry(key);
            }
            (change, result)
        })
    }
    #[cfg(feature = "search")]
    fn native_search_cache(&self) -> Option<&search::order::Cache> {
        Some(self.search_cache())
    }
    #[cfg(feature = "search")]
    fn native_search_scope<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        self.transaction_scope(run)
    }
    fn native_note_subexpiry(&self, key: &[u8]) {
        self.native_expiry_note(key);
    }
    fn native_sweep_subexpiry(&self, budget: usize) -> io::Result<usize> {
        self.native_expiry_sweep(self, budget)
    }
    fn native_sweep_expired(&self, budget: usize) -> io::Result<()> {
        self.native_expiry_sweep_with(self, budget, || self.sweep(8).map(drop))
            .map(drop)
    }
    fn native_set_active_expiry(&self, enabled: bool) {
        self.native_expiry_enable(enabled);
    }
    fn native_active_expiry_enabled(&self) -> bool {
        self.native_expiry_enabled()
    }
    fn native_set_replica_mode(&self, replica: bool) {
        self.native_expiry_replica(replica);
    }
    #[cfg(feature = "key-watch")]
    fn native_observe_keys(&self, observer: &Arc<crate::KeyObserver>) -> io::Result<()> {
        self.observe_keys(observer)
    }
    fn native_set_expiry_pause(&self, until: u64) {
        self.native_expiry_pause(until);
    }
    fn native_lazy_expiry_enabled(&self) -> bool {
        self.native_expiry_lazy_enabled()
    }
    fn native_time_millis(&self) -> u64 {
        self.times()
            .ok()
            .and_then(|(wall, _)| wall.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as u64)
    }
    fn native_expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<bool>,
    ) -> io::Result<bool> {
        #[cfg(not(feature = "search"))]
        if admission::metadata(key) {
            return admission::expire_metadata(self, key, at, accept);
        }
        let edit = |rows: &[Option<EntryRef<'_, [u8]>>]| {
            let accepted = accept(rows[0])? && rows[0].is_some();
            let edit = if accepted && at.is_some_and(|at| at <= self.native_time_instant()) {
                Change::Delete.into()
            } else if accepted && rows[0].unwrap().expires_at != at {
                crate::TransactionEdit::Expiration(at)
            } else {
                Change::Keep.into()
            };
            Ok((vec![edit], accepted))
        };
        #[cfg(not(feature = "search"))]
        {
            // Expiry changes visibility without rewriting Search projections.
            self.native_unindexed_transaction(&[key], edit)
        }
        #[cfg(feature = "search")]
        {
            self.native_transaction(&[key], edit)
        }
    }
    fn native_entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.read_entry(key, read)
    }
    fn native_transaction<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            admission::transaction(self, keys, edit)
        }
        #[cfg(feature = "search")]
        {
            self.native_transaction_with_publish(keys, edit, || {})
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_transaction<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.native_unindexed_transaction_with_publish(keys, edit, || {})
    }
    fn native_transaction_lookup<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            &dyn Fn(usize) -> bool,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            admission::transaction_lookup(self, keys, edit)
        }
        #[cfg(feature = "search")]
        {
            let lazy_expiry = self.native_lazy_expiry_enabled();
            self.transaction_observed_with_publish(
                keys,
                |entries, expired| {
                    let (edits, result) = edit(entries, &|index| {
                        lazy_expiry
                            && 1u64
                                .checked_shl(index as u32)
                                .is_some_and(|mask| expired & mask != 0)
                    })?;
                    for (key, edit) in keys.iter().zip(&edits) {
                        note_subexpiry_edit(self, key, edit);
                    }
                    Ok((edits, result))
                },
                || {},
            )
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_transaction_lookup<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            &dyn Fn(usize) -> bool,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        let lazy_expiry = self.native_lazy_expiry_enabled();
        self.transaction_observed_with_publish(
            keys,
            |entries, expired| {
                let (edits, result) = edit(entries, &|index| {
                    lazy_expiry
                        && 1u64
                            .checked_shl(index as u32)
                            .is_some_and(|mask| expired & mask != 0)
                })?;
                for (key, edit) in keys.iter().zip(&edits) {
                    note_subexpiry_edit(self, key, edit);
                }
                Ok((edits, result))
            },
            || {},
        )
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
        observed_position(keys, observed_index)?;
        if keys.len() > crate::MAX_WRITE_KEYS || observed_index >= u64::BITS as usize {
            return observed_transaction_scope(self, keys, observed_index, edit);
        }
        self.transaction_observed_with_publish(
            keys,
            |entries, expired| {
                let (edits, result) = edit(entries, expired & (1u64 << observed_index) != 0)?;
                for (key, edit) in keys.iter().zip(&edits) {
                    note_subexpiry_edit(self, key, edit);
                }
                Ok((edits, result))
            },
            || {},
        )
    }
    fn native_transaction_with_publish<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            admission::transaction_with_publish::<false, _, _, _>(self, keys, edit, published)
        }
        #[cfg(feature = "search")]
        {
            if keys.len() == 1 && self.native_lazy_expiry_enabled() {
                return self.transaction_observed_with_publish(
                    keys,
                    |rows, expired| {
                        let (mut edits, result) = edit(rows)?;
                        if expired != 0
                            && let Some(edit) = edits.first_mut()
                            && matches!(
                                edit,
                                crate::TransactionEdit::Value(Change::Keep)
                                    | crate::TransactionEdit::Touch
                            )
                        {
                            *edit = Change::Delete.into();
                        }
                        for (key, edit) in keys.iter().zip(&edits) {
                            note_subexpiry_edit(self, key, edit);
                        }
                        Ok((edits, result))
                    },
                    published,
                );
            }
            self.transaction_edits_with_publish(
                keys,
                |rows| {
                    let (edits, result) = edit(rows)?;
                    for (key, edit) in keys.iter().zip(&edits) {
                        note_subexpiry_edit(self, key, edit);
                    }
                    Ok((edits, result))
                },
                published,
            )
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_transaction_with_publish<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        if keys.len() == 1 && self.native_lazy_expiry_enabled() {
            return self.transaction_observed_with_publish(
                keys,
                |rows, expired| {
                    let (mut edits, result) = edit(rows)?;
                    if expired != 0
                        && let Some(edit) = edits.first_mut()
                        && matches!(
                            edit,
                            crate::TransactionEdit::Value(Change::Keep)
                                | crate::TransactionEdit::Touch
                        )
                    {
                        *edit = Change::Delete.into();
                    }
                    for (key, edit) in keys.iter().zip(&edits) {
                        note_subexpiry_edit(self, key, edit);
                    }
                    Ok((edits, result))
                },
                published,
            );
        }
        self.transaction_edits_with_publish(
            keys,
            |rows| {
                let (edits, result) = edit(rows)?;
                for (key, edit) in keys.iter().zip(&edits) {
                    note_subexpiry_edit(self, key, edit);
                }
                Ok((edits, result))
            },
            published,
        )
    }
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.read_many_all(keys, read)
    }
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        let owned = pairs
            .iter()
            .map(|(key, value)| (key.to_vec(), value.to_vec()))
            .collect();
        #[cfg(feature = "search")]
        {
            self.replace_many_owned(owned)
        }
        #[cfg(not(feature = "search"))]
        {
            self.replace_native_many_owned(owned)
        }
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.ttl(key)
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        #[cfg(not(feature = "search"))]
        if admission::metadata(key) {
            return admission::expire_metadata(self, key, at, |row| {
                Ok(row.is_some_and(|row| at.is_some() || row.expires_at.is_some()))
            });
        }
        self.set_expiration_if(key, at, |old| at.is_some() || old.is_some())
    }
    fn native_read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.read(key, f)
    }
    fn native_update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            admission::update(self, key, f)
        }
        #[cfg(feature = "search")]
        {
            self.update_observed(key, |entry, expired| {
                let (change, result) = f(entry);
                let change = expire_noop(change, expired && self.native_lazy_expiry_enabled());
                if let Change::Put { value, .. } = &change
                    && has_subexpiry(value)
                {
                    self.native_note_subexpiry(key);
                }
                (change, result)
            })
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>, bool) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.update_observed(key, f)
    }
    fn native_byte_edit<R>(
        &self,
        key: &[u8],
        _intent: WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(crate::ByteEdit, R)>,
    ) -> io::Result<R> {
        #[cfg(not(feature = "search"))]
        {
            admission::byte_edit(self, key, _intent, prepare)
        }
        #[cfg(feature = "search")]
        {
            self.edit_bytes_observed(key, |entry, expired| {
                let (mut edit, result) = prepare(entry)?;
                if expired
                    && self.native_lazy_expiry_enabled()
                    && matches!(edit, crate::ByteEdit::Value(Change::Keep))
                {
                    edit = Change::Delete.into();
                }
                Ok((edit, result))
            })
        }
    }

    #[cfg(not(feature = "search"))]
    fn native_unindexed_byte_edit<R>(
        &self,
        key: &[u8],
        _intent: WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(crate::ByteEdit, R)>,
    ) -> io::Result<R> {
        self.edit_bytes_observed(key, |entry, expired| {
            let (mut edit, result) = prepare(entry)?;
            if expired
                && self.native_lazy_expiry_enabled()
                && matches!(edit, crate::ByteEdit::Value(Change::Keep))
            {
                edit = Change::Delete.into();
            }
            Ok((edit, result))
        })
    }
    fn native_put(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
        #[cfg(all(test, target_os = "linux", not(feature = "search")))]
        admission_test_hook::run(admission_test_hook::Point::BeforePut);

        #[cfg(feature = "search")]
        {
            search::order::borrowed_update(self, key, |_| (Change::set(value), ()))
        }
        #[cfg(not(feature = "search"))]
        {
            self.put_permanent(key, value, true)
        }
    }
}

#[derive(Debug, Clone)]
pub struct Native<B>(B);
impl<B> Native<B> {
    pub fn new(backend: B) -> Self {
        Self(backend)
    }
    pub fn backend(&self) -> &B {
        &self.0
    }
}

const ESC: u8 = 0xff;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
fn wrong_type() -> io::Error {
    invalid("WRONGTYPE Operation against a key holding the wrong kind of value")
}
fn corrupt() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid encoded collection")
}

/// Redis DIGEST returns the lowercase hex representation of XXH3-64.
pub fn string_digest(bytes: &[u8]) -> [u8; 16] {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let hash = xxhash_rust::xxh3::xxh3_64(bytes).to_be_bytes();
    let mut out = [0; 16];
    for (chunk, byte) in out.as_chunks_mut::<2>().0.iter_mut().zip(hash) {
        chunk[0] = HEX[usize::from(byte >> 4)];
        chunk[1] = HEX[usize::from(byte & 15)];
    }
    out
}

/// Most strings are also their physical representation and can be borrowed directly.
pub fn encode_string(value: &[u8]) -> Cow<'_, [u8]> {
    if value.first() != Some(&ESC) {
        return Cow::Borrowed(value);
    }
    let mut out = Vec::with_capacity(value.len() + 1);
    out.push(ESC);
    out.extend_from_slice(value);
    Cow::Owned(out)
}
pub fn encode_owned_string(mut value: Vec<u8>) -> Vec<u8> {
    if value.first() == Some(&ESC) {
        value.insert(0, ESC);
    }
    value
}
pub fn decode_string(value: &[u8]) -> io::Result<&[u8]> {
    match value {
        [ESC, ESC, ..] => Ok(&value[1..]),
        [ESC, ..] => Err(wrong_type()),
        _ => Ok(value),
    }
}

/// A grouped stream stores its directory after an immutable record prefix.
#[cfg(feature = "persistence")]
pub(crate) fn stream_directory_offset(value: &[u8]) -> Option<usize> {
    if !value.starts_with(&[ESC, stream::GROUP_TAG]) {
        return None;
    }
    let (data, size) = value.split_last_chunk::<4>()?;
    let directory_size = u32::from_le_bytes(*size) as usize;
    let offset = data.len().checked_sub(directory_size)?;
    (directory_size != 0 && offset >= 46).then_some(offset)
}

/// Logical Redis type of a live physical value.
pub fn value_type(value: &[u8]) -> io::Result<&'static str> {
    match value {
        [ESC, b'a', ..] => Ok("array"),
        [ESC, b'r', ..] => Ok("bitmap"),
        [ESC, suggest::TAG, ..] => Ok("trietype0"),
        [ESC, b'h' | b'H' | b'e' | b'E', ..] => Ok("hash"),
        [ESC, b'l', ..] => Ok("list"),
        [ESC, b's' | b'S' | b'u' | b'U', ..] => Ok("set"),
        [ESC, b'z', ..] => Ok("zset"),
        [ESC, b'y' | b'Y', ..] => Ok("stream"),
        [ESC, b'v', ..] => Ok("vectorset"),
        [ESC, b'B', ..] => Ok("MBbloom--"),
        [ESC, b'C', ..] => Ok("MBbloomCF"),
        [ESC, b'M', ..] => Ok("CMSk-TYPE"),
        [ESC, b'K', ..] => Ok("TopK-TYPE"),
        [ESC, b'T', ..] => Ok("TDIS-TYPE"),
        [ESC, b'j', ..] => Ok("ReJSON-RL"),
        // Type identity belongs to the native format, including opaque values
        // recovered by a build without the time-series command capability.
        [ESC, b't', ..] => Ok("TSDB-TYPE"),
        _ => decode_string(value).map(|_| "string"),
    }
}

impl<B: NativeBackend> Native<B> {
    /// Publish an observer invalidation without copying or rewriting a value.
    /// A staged backend retains this event until its outer transaction commits.
    #[doc(hidden)]
    pub fn invalidate_observers(&self, key: &[u8]) -> io::Result<()> {
        self.0
            .native_transaction(&[key], |_| Ok((vec![crate::TransactionEdit::Touch], ())))
    }
    /// Borrow a string under its shard guard without decoding or copying its bytes.
    pub fn read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.0
            .native_read(key, |value| Ok(f(value.map(decode_string).transpose()?)))?
    }
    pub fn get(&self, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        self.read(key, |v| v.map(<[u8]>::to_vec))
    }
    pub fn set(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
        self.0.native_put(key, &encode_string(value))
    }
    pub fn del(&self, key: &[u8]) -> io::Result<bool> {
        self.0
            .native_indexed_update(key, WriteIntent::All, |entry| {
                if entry.is_some() {
                    (Change::Delete, true)
                } else {
                    (Change::Keep, false)
                }
            })
    }
    pub fn exists(&self, key: &[u8]) -> io::Result<bool> {
        self.0.native_read(key, |value| value.is_some())
    }
    pub fn key_type(&self, key: &[u8]) -> io::Result<&'static str> {
        self.0
            .native_read(key, |value| value.map_or(Ok("none"), value_type))?
    }

    // A failed edit must neither mutate the table nor append a journal record.
    // Successful replacements retain the live key's absolute deadline.
    fn edit<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<&[u8]>) -> io::Result<(Change<Vec<u8>>, R)>,
    ) -> io::Result<R> {
        self.edit_with_intent(key, WriteIntent::All, f)
    }
    fn edit_with_intent<R>(
        &self,
        key: &[u8],
        intent: WriteIntent<'_>,
        f: impl FnOnce(Option<&[u8]>) -> io::Result<(Change<Vec<u8>>, R)>,
    ) -> io::Result<R> {
        self.0
            .native_indexed_update(key, intent, |entry| match f(entry.map(|e| e.value)) {
                Ok((mut change, result)) => {
                    if let Change::Put { expires_at, .. } = &mut change {
                        *expires_at = entry.and_then(|e| e.expires_at);
                    }
                    (change, Ok(result))
                }
                Err(e) => (Change::Keep, Err(e)),
            })?
    }
}

#[cfg(test)]
mod tests;
