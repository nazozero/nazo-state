//! RESP adapter for the public in-memory byte store.
use crate::engine::Engine;
pub use nazo_state::ByteStore as Memory;
use nazo_state::native::NativeBackend;
use nazo_state::{Change, EntryRef};
use std::io;
use std::time::Instant;

// Keep the general borrowed update out of the permanent-write entry. A
// deadline still uses the same indexed update and publication boundary.
#[cfg(feature = "search")]
#[inline(never)]
fn put_with_deadline(db: &Memory, key: &[u8], val: &[u8], at: Instant) -> io::Result<()> {
    crate::indexing::borrowed_update(db, key, |_| {
        (
            Change::Put {
                value: val,
                expires_at: Some(at),
            },
            (),
        )
    })
}

impl Engine for Memory {
    fn opaque_search_catalog(&self) -> bool {
        self.native_opaque_search_catalog()
    }
    fn memory_view(&self) -> Option<&dyn nazo_state::MemoryIntrospection> {
        Some(self)
    }
    #[cfg(feature = "search")]
    fn search_cache(&self) -> Option<&nazo_state::native::search::order::Cache> {
        Some(Memory::search_cache(self))
    }
    fn bitmap_default_roaring(&self) -> bool {
        Memory::bitmap_default_roaring(self)
    }
    fn bitmap_roaring(&self) -> bool {
        Memory::bitmap_roaring(self)
    }
    fn set_bitmap_default_roaring(&self, enabled: bool) -> io::Result<()> {
        Memory::set_bitmap_default_roaring(self, enabled);
        Ok(())
    }
    fn array_config(&self) -> nazo_state::native::ArrayConfig {
        self.native_array_config()
    }
    fn stream_config(&self) -> nazo_state::native::StreamConfig {
        self.native_stream_config()
    }
    fn set_array_config(&self, config: nazo_state::native::ArrayConfig) -> io::Result<()> {
        Memory::set_array_config(self, config)
    }
    fn set_stream_config(&self, config: nazo_state::native::StreamConfig) -> io::Result<()> {
        Memory::set_stream_config(self, config)
    }
    fn indexed_move<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        crate::indexing::move_between(self, keys, run)
    }
    fn indexed_rename<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        crate::indexing::rename(self, keys, run)
    }
    fn indexed_commit<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        crate::indexing::transaction(self, keys, run)
    }
    #[cfg(feature = "search")]
    fn search_matches(&self, key: &[u8]) -> bool {
        self.search_cache().matches(key)
    }
    fn indexed_update<R>(
        &self,
        key: &[u8],
        intent: nazo_state::native::WriteIntent<'_>,
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        crate::indexing::update(self, key, intent, edit)
    }
    fn set_active_expiry(&self, enabled: bool) {
        self.native_set_active_expiry(enabled);
    }
    #[cfg(feature = "replication")]
    fn set_replica_mode(&self, replica: bool) {
        self.native_set_replica_mode(replica);
    }
    fn observe_keys(&self, observer: &std::sync::Arc<nazo_state::KeyObserver>) -> io::Result<()> {
        self.native_observe_keys(observer)
    }
    fn set_expiry_pause(&self, until: u64) {
        self.native_set_expiry_pause(until);
    }
    fn lazy_expiry_enabled(&self) -> bool {
        self.native_lazy_expiry_enabled()
    }
    fn replace_snapshot_with_publish(
        &self,
        entries: Vec<nazo_state::SnapshotEntry>,
        published: impl FnOnce(),
    ) -> io::Result<()> {
        Memory::replace_snapshot_with_publish(self, entries, published)
    }
    #[cfg(feature = "search")]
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
        let apply = |read: &dyn nazo_state::TransactionRead| {
            let (edits, result) = run(read)?;
            for (key, edit) in &edits {
                nazo_state::native::note_subexpiry_edit(self, key, edit);
            }
            Ok((edits, result))
        };
        if crate::replay::replaying() {
            self.transaction_replay_scope_with_publish(apply, crate::client::tracking::published)
        } else {
            self.transaction_scope_with_publish(apply, crate::client::tracking::published)
        }
    }
    fn watch_keys(&self, keys: &[&[u8]]) -> io::Result<Vec<nazo_state::KeyWatch>> {
        Memory::watch_keys(self, keys)
    }

    fn commit_observed<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            u64,
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.transaction_observed_with_publish(
            keys,
            |entries, expired| {
                let (edits, result) = run(entries, expired)?;
                for (key, edit) in keys.iter().zip(&edits) {
                    nazo_state::native::note_subexpiry_edit(self, key, edit);
                }
                Ok((edits, result))
            },
            crate::client::tracking::published,
        )
    }

    fn commit_commands<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.native_transaction_with_publish(keys, run, crate::client::tracking::published)
    }

    fn contains_key(&self, key: &[u8]) -> io::Result<bool> {
        Ok(Memory::contains_key(self, key))
    }
    fn replace_if_present(&self, key: &[u8], v: &[u8]) -> io::Result<bool> {
        #[cfg(feature = "search")]
        {
            Ok(Memory::replace_if_present(self, key, v))
        }
        #[cfg(not(feature = "search"))]
        {
            crate::indexing::borrowed_update(self, key, |row| {
                (
                    if row.is_some() {
                        Change::Put {
                            value: v,
                            expires_at: None,
                        }
                    } else {
                        Change::Keep
                    },
                    row.is_some(),
                )
            })
        }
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
    fn routing_entry<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        Ok(Memory::read_entry_no_expire_at(self, key, at, read))
    }
    fn put(&self, key: &[u8], val: &[u8], at: Option<Instant>) -> io::Result<()> {
        match at {
            // Service admission remains separate from core feature unification.
            #[cfg(feature = "search")]
            None => self.native_put(key, val)?,
            #[cfg(feature = "search")]
            Some(at) => put_with_deadline(self, key, val, at)?,
            #[cfg(not(feature = "search"))]
            _ => crate::indexing::borrowed_update(self, key, |_| {
                (
                    Change::Put {
                        value: val,
                        expires_at: at,
                    },
                    (),
                )
            })?,
        }
        if nazo_state::native::has_subexpiry(val) {
            self.native_note_subexpiry(key);
        }
        Ok(())
    }
    fn byte_edit<R>(
        &self,
        key: &[u8],
        intent: nazo_state::native::WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(nazo_state::ByteEdit, R)>,
    ) -> io::Result<R> {
        crate::indexing::byte_edit(self, key, intent, prepare)
    }
    fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        crate::indexing::update(self, key, nazo_state::native::WriteIntent::All, f)
    }
    fn update_borrowed<'a, R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        crate::indexing::borrowed_update(self, key, f)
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
        crate::indexing::update(self, key, nazo_state::native::WriteIntent::All, |old| {
            (
                if old.is_some() {
                    Change::Delete
                } else {
                    Change::Keep
                },
                old.is_some(),
            )
        })
    }
    fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        let _peek = nazo_state::AccessNoTouch::enter();
        self.entry(key, |row| row.map(|entry| entry.expires_at))
    }
    fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<std::time::Duration>>> {
        let _peek = nazo_state::AccessNoTouch::enter();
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
        #[cfg(feature = "search")]
        {
            Memory::replace_many_slice(self, entries)
        }
        #[cfg(not(feature = "search"))]
        {
            crate::indexing::replace_many(self, entries)
        }
    }
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        #[cfg(feature = "search")]
        {
            let mut keys = keys;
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
        #[cfg(not(feature = "search"))]
        {
            crate::indexing::remove_many(self, &keys.collect::<Vec<_>>())
        }
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        Memory::read_many_all(self, keys, read)
    }
    fn sweep(&self) -> io::Result<()> {
        self.native_sweep_expired(128)
    }
}

#[cfg(test)]
mod tests;
