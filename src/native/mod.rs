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

mod bitmap;
pub use bitmap::{BitAction, BitField, BitOverflow};
mod geo;
pub use geo::GeoPoint;
mod hash;
pub use hash::expiry::{
    HashCondition, HashDeadline, HashExpireCondition, expire_hash_fields, hash_field_deadline,
    hash_next_expiration, hash_value_alive, visit_hash_fields,
};
mod hyperloglog;
pub use hyperloglog::HyperLogLog;
#[cfg(feature = "json")]
mod json;
#[cfg(feature = "json")]
pub use json::{DocumentPath, JsonEdit, JsonSetMode, json_mset_changes};
mod list;
mod ordered;
mod packed;
pub mod probabilistic;
#[cfg(feature = "persistence")]
mod published;
#[cfg(feature = "search")]
pub mod search;
mod set;
pub use set::{encode_set, set_members};
mod sorted_set;
pub use sorted_set::{ZAddOptions, encode_sorted_set, sorted_set_members};
mod stream;
mod string;
pub mod timeseries;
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
pub use vector::{
    MAX_VECTOR_DIMENSIONS, Quantization, VectorAdd, VectorFilter, VectorHit, VectorInfo,
    VectorNeighbors, VectorQuery, VectorRaw, VectorSearch,
};

/// Physical reads, updates and atomic batches supplied by an engine or logical database.
pub trait NativeBackend {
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
    fn native_put(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
        self.native_update(key, |_| (Change::set(value.to_vec()), ()))
    }
}

macro_rules! forward_backend {
    ($ty:ty) => {
        impl<B: NativeBackend + ?Sized> NativeBackend for $ty {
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
            fn native_put(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
                (**self).native_put(key, value)
            }
        }
    };
}
forward_backend!(&B);
forward_backend!(Arc<B>);

impl NativeBackend for ByteStore {
    fn native_expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<bool>,
    ) -> io::Result<bool> {
        match self.try_update_expiration(key, |entry| {
            if !accept(entry).map_err(Some)? || entry.is_none() {
                return Err(None);
            }
            Ok((at, ()))
        }) {
            Ok(()) => Ok(true),
            Err(None) => Ok(false),
            Err(Some(error)) => Err(error),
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
        self.transaction_edits(keys, edit)
    }
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.read_many_all(keys, read)
    }
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        self.replace_many_slice(pairs)
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        Ok(self.ttl(key))
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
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
        self.update_encoded(key, f)
    }
    fn native_put(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
        self.set(key, value);
        Ok(())
    }
}

#[cfg(feature = "persistence")]
impl<const SYNC: bool> NativeBackend for crate::PersistentStore<SYNC> {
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
        let mut error = None;
        let changed = self.inspect_and_set_expiration(key, at, |entry| match accept(entry) {
            Ok(allow) => allow,
            Err(failure) => {
                error = Some(failure);
                false
            }
        })?;
        error.map_or(Ok(changed), Err)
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
        self.transaction_edits(keys, edit)
    }
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.read_many_all(keys, read)
    }
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        self.replace_many_owned(
            pairs
                .iter()
                .map(|(k, v)| (k.to_vec(), v.to_vec()))
                .collect(),
        )
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.ttl(key)
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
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
        self.update(key, f)
    }
    fn native_put(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
        self.put(key, value, None)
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
        [ESC, b'h' | b'H' | b'e' | b'E', ..] => Ok("hash"),
        [ESC, b'l', ..] => Ok("list"),
        [ESC, b's' | b'S', ..] => Ok("set"),
        [ESC, b'z', ..] => Ok("zset"),
        [ESC, b'y' | b'Y', ..] => Ok("stream"),
        [ESC, b'v', ..] => Ok("vectorset"),
        [ESC, b'B', ..] => Ok("MBbloom--"),
        [ESC, b'C', ..] => Ok("MBbloomCF"),
        [ESC, b'M', ..] => Ok("CMSk-TYPE"),
        [ESC, b'K', ..] => Ok("TopK-TYPE"),
        [ESC, b'T', ..] => Ok("TDIS-TYPE"),
        [ESC, b'j', ..] => Ok("ReJSON-RL"),
        [ESC, timeseries::TAG, ..] => Ok("TSDB-TYPE"),
        _ => decode_string(value).map(|_| "string"),
    }
}

impl<B: NativeBackend> Native<B> {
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
        self.0.native_update(key, |entry| {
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
        self.0
            .native_update(key, |entry| match f(entry.map(|e| e.value)) {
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
