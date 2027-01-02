//! Typed views over byte-addressed state.

mod backend;
mod decimal;
use crate::time::{Duration, Instant};
use crate::{ByteStore, Change, EntryRef};
use backend::Backend;
pub use decimal::DecimalI64;
use std::io;
use std::marker::PhantomData;
use std::sync::Arc;

mod private {
    pub trait Sealed {
        /// Whether the physical table may adopt this encoder's existing allocation.
        const OWNS_BUFFER: bool;

        fn has_key_tail(&self, _key_len: usize) -> bool {
            false
        }
    }
    impl Sealed for Vec<u8> {
        const OWNS_BUFFER: bool = true;

        fn has_key_tail(&self, key_len: usize) -> bool {
            self.capacity() - self.len() == key_len
        }
    }
    impl<const N: usize> Sealed for [u8; N] {
        const OWNS_BUFFER: bool = false;
    }
}

/// Owned encoder output eligible for physical publication. A custom codec
/// can return a Vec or a fixed-size byte array. Keeping this boundary sealed
/// ensures conversion and destruction cannot execute application code after
/// publication begins.
pub trait OwnedBytes: AsRef<[u8]> + Into<Vec<u8>> + private::Sealed {}
impl OwnedBytes for Vec<u8> {}
impl<const N: usize> OwnedBytes for [u8; N] {}

/// Wire representation of a key or value. Key equality is exact encoded byte
/// equality: each logical key needs one canonical, collision-free encoding.
/// Applications sharing a collection must agree on its encoding across versions
/// and languages. The engine adds no type tag or framing to these bytes.
///
/// An encoding may borrow the input, own a buffer, or keep a small fixed-width
/// representation on the stack. A decoded view can borrow its input until the
/// read callback returns. Decoders must validate any invariants of their view.
pub trait Codec {
    type Encoded<'a>: AsRef<[u8]> + Into<Vec<u8>>
    where
        Self: 'a;
    type View<'a>;

    fn encode(&self) -> io::Result<Self::Encoded<'_>>;
    fn decode(bytes: &[u8]) -> io::Result<Self::View<'_>>;

    /// Produce the same wire representation when ownership can be transferred.
    /// The default preserves an encoder's owned buffer when it converts to Vec.
    fn into_encoded(self) -> io::Result<impl OwnedBytes>
    where
        Self: Sized,
    {
        Ok(Into::<Vec<u8>>::into(self.encode()?))
    }
}

macro_rules! integer_codecs {
    ($($ty:ty),+ $(,)?) => {$(
        impl Codec for $ty {
            type Encoded<'a> = [u8; size_of::<Self>()];
            type View<'a> = Self;

            #[inline]
            fn encode(&self) -> io::Result<Self::Encoded<'_>> {
                Ok(self.to_le_bytes())
            }
            #[inline]
            fn decode(bytes: &[u8]) -> io::Result<Self> {
                let bytes = bytes.try_into()
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid integer width"))?;
                Ok(Self::from_le_bytes(bytes))
            }
            #[inline]
            fn into_encoded(self) -> io::Result<impl OwnedBytes> {
                Ok(self.to_le_bytes())
            }
        }
    )+};
}
integer_codecs!(u8, u16, u32, u64, u128, i8, i16, i32, i64, i128);

impl Codec for [u8] {
    type Encoded<'a> = &'a [u8];
    type View<'a> = &'a [u8];

    fn encode(&self) -> io::Result<&[u8]> {
        Ok(self)
    }
    fn decode(bytes: &[u8]) -> io::Result<&[u8]> {
        Ok(bytes)
    }
}

impl Codec for Vec<u8> {
    type Encoded<'a> = &'a [u8];
    type View<'a> = &'a [u8];

    fn encode(&self) -> io::Result<&[u8]> {
        Ok(self)
    }
    fn decode(bytes: &[u8]) -> io::Result<&[u8]> {
        Ok(bytes)
    }
    fn into_encoded(self) -> io::Result<impl OwnedBytes> {
        Ok(self)
    }
}

impl Codec for str {
    type Encoded<'a> = &'a [u8];
    type View<'a> = &'a str;

    fn encode(&self) -> io::Result<&[u8]> {
        Ok(self.as_bytes())
    }
    fn decode(bytes: &[u8]) -> io::Result<&str> {
        str::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

impl Codec for String {
    type Encoded<'a> = &'a [u8];
    type View<'a> = &'a str;

    fn encode(&self) -> io::Result<&[u8]> {
        Ok(self.as_bytes())
    }
    fn decode(bytes: &[u8]) -> io::Result<&str> {
        str::decode(bytes)
    }
    fn into_encoded(self) -> io::Result<impl OwnedBytes> {
        Ok(self.into_bytes())
    }
}

/// A decoded value with its exclusive monotonic deadline.
pub struct TypedEntry<V> {
    pub value: V,
    pub expires_at: Option<Instant>,
}

/// One ordered atomic snapshot. Each call to `get` decodes only its requested
/// position. A field projection skips the full value decoder. An ignored malformed
/// value cannot fail another position.
pub struct TypedSnapshot<'a, V: Codec + ?Sized> {
    bytes: &'a [Option<&'a [u8]>],
    codec: PhantomData<fn(&V)>,
}
impl<V: Codec + ?Sized> TypedSnapshot<'_, V> {
    pub fn len(&self) -> usize {
        self.bytes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
    /// Return the decoded entry at this position. Panics if the index is out of bounds.
    pub fn get(&self, index: usize) -> io::Result<Option<V::View<'_>>> {
        self.project(index, V::decode)
    }

    /// Read a field directly from this position's wire bytes. The projector
    /// validates the bytes it consumes and is skipped for a missing or expired value.
    /// Its result may borrow from the snapshot. Panics for an out-of-bounds index.
    pub fn project<'a, R>(
        &'a self,
        index: usize,
        project: impl FnOnce(&'a [u8]) -> io::Result<R>,
    ) -> io::Result<Option<R>> {
        self.bytes[index].map(project).transpose()
    }
}

/// A codec-specific view over a byte collection. Clones share the same storage.
pub struct TypedStore<K: ?Sized, V: ?Sized, B = ByteStore> {
    bytes: Arc<B>,
    types: PhantomData<fn(&K, &V)>,
}

impl<K: ?Sized, V: ?Sized, B> Clone for TypedStore<K, V, B> {
    fn clone(&self) -> Self {
        Self::from_bytes(Arc::clone(&self.bytes))
    }
}

impl<K: ?Sized, V: ?Sized, B> TypedStore<K, V, B> {
    /// Attach a view to bytes using the caller's wire schema.
    pub fn from_bytes(bytes: Arc<B>) -> Self {
        Self {
            bytes,
            types: PhantomData,
        }
    }

    /// Direct byte operations on the same physical collection.
    pub fn raw(&self) -> &B {
        &self.bytes
    }
}

impl<K: Codec + ?Sized, V: Codec + ?Sized, B: Backend> TypedStore<K, V, B> {
    /// Decode a live value under shared protection. Missing values skip decoding.
    /// The callback and codec must not re-enter this collection.
    ///
    /// ```compile_fail
    /// use nazo_state::NazoState;
    /// let users = NazoState::new().collection::<u64, str>("users");
    /// let escaped = users.read(&1, |v| v.unwrap()).unwrap();
    /// println!("{escaped}");
    /// ```
    pub fn read<R>(
        &self,
        key: &K,
        read: impl for<'a> FnOnce(Option<V::View<'a>>) -> R,
    ) -> io::Result<R> {
        let mut pending = Some(read);
        self.bytes.read_bytes(key.encode()?.as_ref(), |bytes| {
            let decoded = bytes.map(V::decode).transpose()?;
            Ok(pending.take().unwrap()(decoded))
        })?
    }

    /// Read a selected field using the collection's typed key and a byte projection.
    /// Only live values invoke the projection. It validates the representation it
    /// consumes and runs under the read guard; the collection's full value decoder
    /// is skipped. The result must be independent of the borrowed input.
    pub fn read_projected<R>(
        &self,
        key: &K,
        project: impl FnOnce(&[u8]) -> io::Result<R>,
    ) -> io::Result<Option<R>> {
        let mut pending = Some(project);
        self.bytes.read_bytes(key.encode()?.as_ref(), |bytes| {
            bytes
                .map(|value| pending.take().unwrap()(value))
                .transpose()
        })?
    }

    /// Atomically modify a fixed-width field at a byte offset in the wire schema.
    /// The caller supplies the offset and field encoding. An absent or expired key
    /// returns false. An invalid range, callback error or panic leaves the original
    /// bytes intact. Only the chosen field is saved for rollback; the full codec is
    /// skipped. Unrelated bytes, the allocation and deadline are preserved.
    /// Durable views can journal just the changed field when it is smaller than
    /// the value and replay can establish the original value and deadline.
    /// Otherwise they journal the full result. On a journal or subsequent health
    /// check error, recovery follows the store's ordinary commit protocol.
    /// The callback runs under the shard lock and must not re-enter the collection.
    pub fn update_field<const N: usize>(
        &self,
        key: &K,
        offset: usize,
        edit: impl FnOnce(&mut [u8; N]) -> io::Result<()>,
    ) -> io::Result<bool> {
        self.bytes
            .update_field_bytes(key.encode()?.as_ref(), offset, edit)
    }

    /// Read one snapshot in input order, including repeated and missing keys.
    pub fn read_many<R>(
        &self,
        keys: &[&K],
        read: impl for<'a> FnOnce(TypedSnapshot<'a, V>) -> io::Result<R>,
    ) -> io::Result<R> {
        if keys.len() > crate::MAX_READ_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::TooManyKeys,
            ));
        }
        let snapshot = |values: &[Option<&[u8]>]| {
            read(TypedSnapshot {
                bytes: values,
                codec: PhantomData,
            })
        };
        // A custom encoding may be a large inline object. Reserve speculative
        // slots only for small handles; larger results grow as encoding succeeds.
        let small = size_of::<K::Encoded<'_>>() <= size_of::<Vec<u8>>();
        if small && let [key] = keys {
            let encoded = key.encode()?;
            return self.bytes.read_many_bytes(&[encoded.as_ref()], snapshot)?;
        }
        if small && let [first, second] = keys {
            return with_encoded_pair(*first, *second, |keys| {
                self.bytes.read_many_bytes(&keys, snapshot)?
            })?;
        }
        let mut encoded = Vec::with_capacity(if small { keys.len() } else { 0 });
        for key in keys {
            encoded.push(key.encode()?);
        }
        let refs: smallvec::SmallVec<[&[u8]; 8]> = encoded.iter().map(AsRef::as_ref).collect();
        self.bytes.read_many_bytes(&refs, snapshot)?
    }

    /// Write a permanent value from a borrowed input. The previous value is
    /// neither decoded nor returned.
    pub fn set(&self, key: &K, value: &V) -> io::Result<()> {
        self.bytes
            .put_bytes(key.encode()?.as_ref(), value.encode()?.as_ref())
    }

    /// Delete by wire key without inspecting or decoding the value.
    pub fn delete(&self, key: &K) -> io::Result<bool> {
        self.bytes.delete_bytes(key.encode()?.as_ref())
    }

    /// Look up a wire key without decoding the value.
    pub fn contains_key(&self, key: &K) -> io::Result<bool> {
        self.bytes.contains_bytes(key.encode()?.as_ref())
    }

    /// Missing or expired keys yield None, while permanent keys yield Some(None).
    pub fn ttl(&self, key: &K) -> io::Result<Option<Option<Duration>>> {
        self.bytes.ttl_bytes(key.encode()?.as_ref())
    }

    /// Change the deadline of a live key without decoding or copying its value.
    pub fn expire(&self, key: &K, at: Option<Instant>) -> io::Result<bool> {
        self.bytes.expire_bytes(key.encode()?.as_ref(), at)
    }
}

impl<K: Codec + ?Sized, V: Codec, B: Backend> TypedStore<K, V, B> {
    /// Consume a value whose encoder can transfer the underlying allocation.
    pub fn set_owned(&self, key: &K, value: V) -> io::Result<()> {
        fn inline<W: OwnedBytes>(_: &W) -> bool {
            !W::OWNS_BUFFER && size_of::<W>() <= size_of::<Vec<u8>>()
        }

        let key = key.encode()?;
        let value = value.into_encoded()?;
        let key = key.as_ref();
        // A blind durable put may encode the whole frame before waiting for
        // its shard. Bound both fields by the existing inline handle size.
        if !B::ADOPTS_OWNED_VALUES || inline(&value) && key.len() <= size_of::<Vec<u8>>() {
            self.bytes.put_bytes(key, value.as_ref())
        } else {
            self.bytes.update_bytes(key, |_| (Change::set(value), ()))
        }
    }

    /// Atomically observe the live value and stage a replacement, deletion or
    /// no change. A codec error, callback error or panic leaves the old state
    /// intact. The callback and codec must not re-enter this collection.
    pub fn update<R>(
        &self,
        key: &K,
        edit: impl for<'a> FnOnce(Option<TypedEntry<V::View<'a>>>) -> io::Result<(Change<V>, R)>,
    ) -> io::Result<R> {
        // The backend runs the closure under its shard guard. A codec may fail
        // before the edit is invoked, or after it has produced an arbitrary R.
        // Keep both owners in this frame so dropping them can safely use the store.
        let mut pending = Some(edit);
        let mut returned = None;
        self.bytes.update_bytes(key.encode()?.as_ref(), |entry| {
            let mut stage = || {
                let decoded = decode_entry::<V>(entry)?;
                let (change, result) = pending.take().unwrap()(decoded)?;
                returned = Some(result);
                encode_change(change, V::into_encoded)
            };
            match stage() {
                Ok(change) => (change, Ok(())),
                Err(error) => (Change::Keep, Err(error)),
            }
        })??;
        Ok(returned.unwrap())
    }

    /// Apply one atomic set of changes to distinct wire keys. All decodes
    /// and encodes succeed before the first mutation or journal append.
    pub fn transaction<const N: usize, R>(
        &self,
        keys: [&K; N],
        edit: impl for<'a> FnOnce(
            [Option<TypedEntry<V::View<'a>>>; N],
        ) -> io::Result<([Change<V>; N], R)>,
    ) -> io::Result<R> {
        let keys = try_array::<N, _>(|i| keys[i].encode())?;
        let mut pending = Some(edit);
        let mut returned = None;
        let mut remaining = None;
        self.bytes
            .transaction_bytes(keys.each_ref().map(AsRef::as_ref), |entries| {
                let mut stage = || {
                    let entries = try_array(|i| decode_entry::<V>(entries[i]))?;
                    let (changes, result) = pending.take().unwrap()(entries)?;
                    returned = Some(result);
                    // In a rejected transaction, later application-owned values
                    // have not entered a codec. Retire them outside all shard locks.
                    let changes = remaining.insert(changes.into_iter());
                    try_array(|_| encode_change(changes.next().unwrap(), V::into_encoded))
                };
                match stage() {
                    Ok(changes) => (changes, Ok(())),
                    Err(e) => (std::array::from_fn(|_| Change::Keep), Err(e)),
                }
            })??;
        Ok(returned.unwrap())
    }
}

#[cfg(feature = "persistence")]
impl<const SYNC: bool> crate::PersistentStore<SYNC> {
    /// Attach typed codecs to this journaled byte store. Every operation,
    /// including direct byte access through the view, uses its durability policy.
    pub fn typed<K: Codec + ?Sized, V: Codec + ?Sized>(self: &Arc<Self>) -> TypedStore<K, V, Self> {
        TypedStore::from_bytes(Arc::clone(self))
    }
}

// Keep the pair's inline slots out of the caller's frame when Encoded is large.
fn with_encoded_pair<K: Codec + ?Sized, R>(
    first: &K,
    second: &K,
    read: impl FnOnce([&[u8]; 2]) -> R,
) -> io::Result<R> {
    let encoded = [first.encode()?, second.encode()?];
    Ok(read(encoded.each_ref().map(AsRef::as_ref)))
}

fn decode_entry<V: Codec + ?Sized>(
    entry: Option<EntryRef<'_, [u8]>>,
) -> io::Result<Option<TypedEntry<V::View<'_>>>> {
    entry
        .map(|e| {
            Ok(TypedEntry {
                value: V::decode(e.value)?,
                expires_at: e.expires_at,
            })
        })
        .transpose()
}

fn encode_change<T, W>(
    change: Change<T>,
    encode: impl FnOnce(T) -> io::Result<W>,
) -> io::Result<Change<W>> {
    Ok(match change {
        Change::Keep => Change::Keep,
        Change::Delete => Change::Delete,
        Change::Put { value, expires_at } => Change::Put {
            value: encode(value)?,
            expires_at,
        },
    })
}

fn try_array<const N: usize, T>(mut get: impl FnMut(usize) -> io::Result<T>) -> io::Result<[T; N]> {
    let mut slots = [const { None }; N];
    for (i, slot) in slots.iter_mut().enumerate() {
        *slot = Some(get(i)?);
    }
    Ok(slots.map(Option::unwrap))
}

#[cfg(all(feature = "disk", any(unix, windows)))]
pub use backend::Backend as TypedBackend;
