//! RESP adapter for the public in-memory byte store.
use crate::engine::Engine;
pub use nazo_state::ByteStore as Memory;
use nazo_state::native::NativeBackend;
use nazo_state::{Change, EntryRef};
use std::io;
use std::time::Instant;

impl Engine for Memory {
    fn replace_snapshot(&self, entries: Vec<nazo_state::SnapshotEntry>) -> io::Result<()> {
        Memory::replace_snapshot(self, entries)
    }
    fn index_entries(
        &self,
        previous: &[nazo_state::native::search::ShardStamp],
        visit: &mut crate::engine::EntryVisitor<'_>,
    ) -> io::Result<Vec<nazo_state::native::search::ShardStamp>> {
        Memory::index_entries(self, previous, visit)
    }
    fn index_snapshot(
        &self,
        previous: &[nazo_state::native::search::ShardStamp],
        visit: &mut nazo_state::native::search::ShardVisit<'_>,
    ) -> io::Result<Vec<nazo_state::native::search::ShardStamp>> {
        Memory::index_snapshot(self, previous, visit)
    }

    fn visit_live_rows(&self, visit: &mut crate::engine::LiveRowVisitor<'_>) -> io::Result<()> {
        Memory::visit_live_rows(self, visit)
    }
    fn scan_keys(
        &self,
        _id: u64,
        cursor: u64,
        count: usize,
        visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        Memory::scan_keys(self, cursor, count, visit)
    }

    const ATOMIC_COMMANDS: bool = true;
    fn command_scope<R>(
        &self,
        run: impl FnOnce(
            &dyn nazo_state::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, nazo_state::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        self.transaction_scope(run)
    }
    fn watch_keys(&self, keys: &[&[u8]]) -> io::Result<Vec<nazo_state::KeyWatch>> {
        Memory::watch_keys(self, keys)
    }

    fn commit_commands<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.transaction_edits(keys, run)
    }

    fn contains_key(&self, key: &[u8]) -> io::Result<bool> {
        Ok(Memory::contains_key(self, key))
    }
    fn replace_if_present(&self, key: &[u8], v: &[u8]) -> io::Result<bool> {
        Ok(Memory::replace_if_present(self, key, v))
    }

    #[inline]
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        Memory::get(self, key, f)
    }
    fn entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        Ok(Memory::read_entry(self, key, read))
    }
    fn put(&self, key: &[u8], val: &[u8], at: Option<Instant>) -> io::Result<()> {
        Memory::put(self, key, val, at)
    }
    fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        Memory::update(self, key, f)
    }
    fn update_borrowed<'a, R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        Memory::update_borrowed(self, key, f)
    }
    fn getdel(
        &self,
        key: &[u8],
        out: &mut Vec<u8>,
        emit: impl FnOnce(&mut Vec<u8>, Option<&[u8]>),
    ) -> io::Result<()> {
        match self.try_take(key, |v| {
            let decoded =
                nazo_state::native::decode_string(v).map_err(|_| crate::engine::WRONGTYPE)?;
            if decoded.len() <= crate::resp::MAX_BULK {
                Ok(())
            } else {
                Err("-ERR value exceeds service limit")
            }
        }) {
            Ok(bytes) => emit(
                out,
                bytes
                    .as_deref()
                    .map(|v| nazo_state::native::decode_string(v).unwrap()),
            ),
            Err(msg) => crate::resp::error(out, msg),
        }
        Ok(())
    }
    fn getex(&self, key: &[u8], at: Option<Instant>, out: &mut Vec<u8>) -> io::Result<()> {
        // bulk writes the bounded error reply on failure. In that case the
        // deadline callback aborts, just as the generic engine returns Keep.
        self.native_expire_if(key, at, |entry| {
            Ok(crate::engine::string_bulk(out, entry.map(|e| e.value)) && entry.is_some())
        })?;
        Ok(())
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        Memory::delete(self, key)
    }
    fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        self.entry(key, |row| row.map(|entry| entry.expires_at))
    }
    fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<std::time::Duration>>> {
        self.entry(key, |row| {
            row.map(|entry| {
                entry
                    .expires_at
                    .map(|at| at.saturating_duration_since(Instant::now()))
            })
        })
    }
    fn expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        Engine::expire_if(self, key, at, |_| true)
    }
    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        self.native_expire_if(key, at, |entry| {
            Ok(entry.is_some_and(|row| accept(row.expires_at)))
        })
    }
    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        Memory::replace_many_slice(self, entries)
    }
    fn remove_many<'a>(
        &self,
        mut keys: impl ExactSizeIterator<Item = &'a [u8]>,
    ) -> io::Result<usize> {
        if keys.len() == 2 {
            let pair = [keys.next().unwrap(), keys.next().unwrap()];
            return self.remove_many_borrowed(&pair);
        }
        // The RESP decoder limits argument count before handing out the iterator.
        let mut views = [b"".as_slice(); nazo_state::MAX_WRITE_KEYS];
        let count = keys.len();
        let views = views
            .get_mut(..count)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "too many keys"))?;
        for (slot, key) in views.iter_mut().zip(keys) {
            *slot = key;
        }
        self.remove_many_borrowed(views)
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        Memory::read_many_all(self, keys, read)
    }
    fn sweep(&self) -> io::Result<()> {
        Memory::sweep(self)
    }
}

#[cfg(test)]
mod tests;
