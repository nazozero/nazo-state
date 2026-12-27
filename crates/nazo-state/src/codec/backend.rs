//! Static dispatch for typed access. Each method enters the public raw contract
//! of the selected deployment, including its journal health and ACK checks.
use crate::time::{Duration, Instant};
use crate::{ByteStore, Change, EntryRef};
use std::io;

type BytesEntry<'a> = Option<EntryRef<'a, [u8]>>;

/// Wire operations behind [`crate::TypedStore`]. Backends own synchronization
/// and publication. Borrowed rows live only through the callback. Batch reads
/// preserve input order and repeats. Transactions reject duplicate keys before
/// invoking the callback and publish all changes together. Expired rows are
/// absent, and a failed field edit must preserve the original value and TTL.
pub trait Backend {
    fn read_bytes<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R>;
    fn read_many_bytes<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R>;
    fn update_field_bytes<const N: usize>(
        &self,
        key: &[u8],
        offset: usize,
        edit: impl FnOnce(&mut [u8; N]) -> io::Result<()>,
    ) -> io::Result<bool>;
    fn put_bytes(&self, key: &[u8], value: &[u8]) -> io::Result<()>;
    fn contains_bytes(&self, key: &[u8]) -> io::Result<bool>;
    fn delete_bytes(&self, key: &[u8]) -> io::Result<bool>;
    fn ttl_bytes(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>>;
    fn expire_bytes(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool>;
    fn update_bytes<R, W: crate::OwnedBytes>(
        &self,
        key: &[u8],
        edit: impl FnOnce(BytesEntry<'_>) -> (Change<W>, R),
    ) -> io::Result<R>;
    fn transaction_bytes<const N: usize, R, W: crate::OwnedBytes>(
        &self,
        keys: [&[u8]; N],
        edit: impl FnOnce([BytesEntry<'_>; N]) -> ([Change<W>; N], R),
    ) -> io::Result<R>;
}

impl Backend for ByteStore {
    fn read_bytes<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        Ok(self.read(key, read))
    }
    fn read_many_bytes<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.read_many_dyn(keys, read)
    }
    fn update_field_bytes<const N: usize>(
        &self,
        key: &[u8],
        offset: usize,
        edit: impl FnOnce(&mut [u8; N]) -> io::Result<()>,
    ) -> io::Result<bool> {
        self.edit_field(key, offset, edit, |_, _, _| Ok(()))
    }
    fn put_bytes(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
        self.set(key, value);
        Ok(())
    }
    fn contains_bytes(&self, key: &[u8]) -> io::Result<bool> {
        Ok(self.contains_key(key))
    }
    fn delete_bytes(&self, key: &[u8]) -> io::Result<bool> {
        self.delete(key)
    }
    fn ttl_bytes(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        Ok(self.ttl(key))
    }
    fn expire_bytes(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.expire(key, at)
    }
    fn update_bytes<R, W: crate::OwnedBytes>(
        &self,
        key: &[u8],
        edit: impl FnOnce(BytesEntry<'_>) -> (Change<W>, R),
    ) -> io::Result<R> {
        self.update_encoded(key, edit)
    }
    fn transaction_bytes<const N: usize, R, W: crate::OwnedBytes>(
        &self,
        keys: [&[u8]; N],
        edit: impl FnOnce([BytesEntry<'_>; N]) -> ([Change<W>; N], R),
    ) -> io::Result<R> {
        self.try_transaction(&keys, |entries| {
            let (changes, out) = edit(std::array::from_fn(|i| entries[i]));
            Ok((changes, out))
        })
    }
}

#[cfg(feature = "persistence")]
impl<const SYNC: bool> Backend for crate::PersistentStore<SYNC> {
    fn read_bytes<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.read(key, read)
    }
    fn read_many_bytes<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.read_many_dyn(keys, read)
    }
    fn update_field_bytes<const N: usize>(
        &self,
        key: &[u8],
        offset: usize,
        edit: impl FnOnce(&mut [u8; N]) -> io::Result<()>,
    ) -> io::Result<bool> {
        self.edit_field(key, offset, edit)
    }
    fn put_bytes(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
        self.put(key, value, None)
    }
    fn contains_bytes(&self, key: &[u8]) -> io::Result<bool> {
        self.read(key, |e| e.is_some())
    }
    fn delete_bytes(&self, key: &[u8]) -> io::Result<bool> {
        self.update(key, |entry| (Change::Delete, entry.is_some()))
    }
    fn ttl_bytes(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.ttl(key)
    }
    fn expire_bytes(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.set_expiration(key, at)
    }
    fn update_bytes<R, W: crate::OwnedBytes>(
        &self,
        key: &[u8],
        edit: impl FnOnce(BytesEntry<'_>) -> (Change<W>, R),
    ) -> io::Result<R> {
        // Keep inline bytes alive through WAL append and publication. The scratch
        // space is bounded by the size of the original ownership-transfer handle.
        if !W::OWNS_BUFFER && size_of::<W>() <= size_of::<Vec<u8>>() {
            let scratch = &mut [0; size_of::<Vec<u8>>()];
            return self.update_borrowed(key, move |entry| {
                let (change, result) = edit(entry);
                let change = match change {
                    Change::Keep => Change::Keep,
                    Change::Delete => Change::Delete,
                    Change::Put { value, expires_at } => {
                        let buffer: &mut [u8] = scratch;
                        let bytes = value.as_ref();
                        let used = &mut buffer[..bytes.len()];
                        used.copy_from_slice(bytes);
                        Change::Put {
                            value: &*used,
                            expires_at,
                        }
                    }
                };
                (change, result)
            });
        }
        self.update(key, |entry| {
            let (change, result) = edit(entry);
            let change = match change {
                Change::Keep => Change::Keep,
                Change::Delete => Change::Delete,
                Change::Put { value, expires_at } => Change::Put {
                    value: value.into(),
                    expires_at,
                },
            };
            (change, result)
        })
    }
    fn transaction_bytes<const N: usize, R, W: crate::OwnedBytes>(
        &self,
        keys: [&[u8]; N],
        edit: impl FnOnce([BytesEntry<'_>; N]) -> ([Change<W>; N], R),
    ) -> io::Result<R> {
        self.transaction_encoded(keys, edit)
    }
}
