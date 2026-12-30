use super::NativeBackend;
use crate::{ByteStore, Change, EntryRef};
use std::{
    io,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub(super) struct BytesOnly<'a> {
    pub(super) raw: &'a ByteStore,
    pub(super) fail: AtomicBool,
}
impl NativeBackend for BytesOnly<'_> {
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.raw.native_read_many(keys, read)
    }
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        self.raw.native_put_many(pairs)
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.raw.native_ttl(key)
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.raw.native_expire(key, at)
    }
    fn native_read<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.raw.native_read(key, read)
    }
    fn native_update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        if self.fail.swap(false, Ordering::AcqRel) {
            Err(io::Error::other("injected expiry write failure"))
        } else {
            self.raw.native_update(key, edit)
        }
    }
}
