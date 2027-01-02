//! Translate typed and native operations to the same byte transactions.
use super::super::{
    Bytes, Operation, WalOp, absolute_deadline, encode_put, encode_put_many, operation,
    put_operation,
};
use super::{Clock, DiskStore, FRAME_HEADER_LEN, Index, encode, index::Row};
#[cfg(feature = "search")]
use crate::native::{WriteIntent, search::order};
use crate::{
    Change, DuplicateKey, EntryRef, OwnedBytes, TransactionEdit, TypedBackend,
    native::NativeBackend,
};
use smallvec::SmallVec;
use std::io;
use std::time::{Duration, Instant};

pub(super) fn distinct<'a>(keys: impl Iterator<Item = &'a [u8]>) -> io::Result<()> {
    let mut ordered: SmallVec<[&[u8]; 4]> = keys.collect();
    ordered.sort_unstable();
    if ordered.windows(2).any(|p| p[0] == p[1]) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, DuplicateKey));
    }
    Ok(())
}

pub(super) fn renewal(
    key: &[u8],
    len: usize,
    at: Option<Instant>,
    clock: Clock,
) -> io::Result<WalOp<'_>> {
    if at.is_some_and(|t| t <= clock.mono) {
        return Ok(Operation::Delete { key: Bytes(key) });
    }
    Ok(Operation::Renew {
        key: Bytes(key),
        value_len: len,
        expires_at: absolute_deadline(at, clock.wall, clock.mono)?,
        no_evict: false,
    })
}

impl DiskStore {
    fn change_expiration(
        &self,
        key: &[u8],
        at: Option<Instant>,
        require_change: bool,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        let mut pending = Some(accept);
        self.write(|index, clock| {
            let Some(pos) = index.live(key, clock.mono) else {
                return Ok((vec![], false));
            };
            if !pending.take().unwrap()(pos.deadline) {
                return Ok((vec![], false));
            }
            if at.is_none() && pos.deadline.is_none() {
                return Ok((vec![], !require_change));
            }
            Ok((encode(&[renewal(key, pos.len, at, clock)?])?, true))
        })
    }

    /// Update a deadline conditionally without reading the stored value.
    pub fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        self.change_expiration(key, at, false, accept)
    }
    /// Read the current deadline directly from the live index.
    pub fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        self.read(|index| Ok(index.live(key, Instant::now()).map(|p| p.deadline)))
    }
    /// Count live positions, including repeated keys.
    pub fn count_existing(&self, keys: &[&[u8]]) -> io::Result<usize> {
        self.read(|index| {
            let now = Instant::now();
            Ok(keys
                .iter()
                .filter(|key| index.live(key, now).is_some())
                .count())
        })
    }
    /// Publish a value and optional deadline in a single frame.
    pub fn put(&self, key: &[u8], value: &[u8], deadline: Option<Instant>) -> io::Result<()> {
        if deadline.is_none() {
            return self.put_bytes(key, value);
        }
        let clock = Clock::now();
        let op = put_operation(key, value, deadline, || Ok(clock.times()))?;
        self.put_frame(|| encode(&[op]), clock, &[(key, value)], deadline)
    }
    /// Remove distinct live keys atomically without materializing old values.
    pub fn remove_many_borrowed(&self, mut keys: Vec<&[u8]>) -> io::Result<usize> {
        keys.sort_unstable();
        keys.dedup();
        self.remove_distinct(&keys)
    }

    // Admit under the writer guard before loading any value or consuming a
    // callback. A deferred edit can then use the ordinary Search transaction.
    fn write_unindexed<R>(
        &self,
        _keys: &[&[u8]],
        prepare: impl FnOnce(&Index, Clock) -> io::Result<(Vec<u8>, R)>,
    ) -> io::Result<R> {
        self.write(|index, clock| {
            #[cfg(feature = "search")]
            order::admit_unindexed(&self.search, _keys.iter().copied())?;
            prepare(index, clock)
        })
    }

    fn update_value<R, W: OwnedBytes>(
        &self,
        key: &[u8],
        pending: &mut Option<impl FnOnce(Row<'_>) -> (Change<W>, R)>,
        typed: bool,
    ) -> io::Result<R> {
        let mut returned = None;
        let prepare = |index: &Index, clock: Clock| {
            let mut bytes = Default::default();
            let row = index.entry(key, clock.mono, &mut bytes)?;
            let (change, result) = pending.take().unwrap()(row);
            returned = Some(result);
            let op = operation(key, &change, || Ok(clock.times()))?;
            Ok((encode(op.as_slice())?, ()))
        };
        // NativeBackend::native_update is itself the raw path used by Search.
        if typed {
            self.write_unindexed(&[key], prepare)?;
        } else {
            self.write(prepare)?;
        }
        Ok(returned.unwrap())
    }

    fn remove_distinct(&self, keys: &[&[u8]]) -> io::Result<usize> {
        let result = self.write_unindexed(keys, |index, clock| {
            let ops: SmallVec<[WalOp; 1]> = keys
                .iter()
                .filter(|key| index.live(key, clock.mono).is_some())
                .map(|key| Operation::Delete { key: Bytes(key) })
                .collect();
            Ok((encode(&ops)?, ops.len()))
        });
        #[cfg(feature = "search")]
        if result.as_ref().is_err_and(order::deferred) {
            return order::remove_many(self, keys);
        }
        result
    }
}

impl NativeBackend for DiskStore {
    const WIDE_PUTS: bool = true;

    fn native_sweep_subexpiry(&self, budget: usize) -> io::Result<usize> {
        self.expiry.sweep(None, self, budget, || Ok(()))
    }
    fn native_sweep_expired(&self, budget: usize) -> io::Result<()> {
        self.maintain(budget)
    }
    fn native_set_active_expiry(&self, enabled: bool) {
        self.expiry.set_active(enabled);
    }
    fn native_active_expiry_enabled(&self) -> bool {
        self.expiry.active(self)
    }
    fn native_set_expiry_pause(&self, until: u64) {
        self.expiry.pause(self, until);
    }
    fn native_lazy_expiry_enabled(&self) -> bool {
        self.expiry.lazy(crate::native::unix_millis)
    }
    #[cfg(feature = "search")]
    fn native_opaque_search_catalog(&self) -> bool {
        self.search.has_catalog()
    }
    #[cfg(feature = "search")]
    fn native_search_cache(&self) -> Option<&crate::native::search::order::Cache> {
        Some(&self.search)
    }
    #[cfg(feature = "search")]
    fn native_search_scope<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        self.transaction_scope_with_publish(run, || {})
    }
    fn native_read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.native_entry(key, |entry| f(entry.map(|row| row.value)))
    }
    fn native_entry<R>(&self, key: &[u8], f: impl FnOnce(Row<'_>) -> R) -> io::Result<R> {
        // The snapshot belongs to this call. Release the guard before decoding.
        let mut bytes = Default::default();
        let entry = self.read(|index| index.entry(key, Instant::now(), &mut bytes))?;
        Ok(f(entry))
    }
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        let values = self.read(|index| index.many(keys, Instant::now()))?;
        let views: Vec<_> = values
            .iter()
            .map(|v| v.as_ref().map(|(b, _)| b.as_slice()))
            .collect();
        Ok(f(&views))
    }
    fn native_put(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
        self.put_bytes(key, value)
    }
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        if pairs.is_empty() {
            return Ok(());
        }
        self.put_frame(
            || {
                let protection = SmallVec::<[bool; 64]>::from_elem(false, pairs.len());
                encode_put_many(pairs, &protection, Vec::new(), FRAME_HEADER_LEN)
            },
            Clock::now(),
            pairs,
            None,
        )
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.read(|index| {
            let now = Instant::now();
            Ok(index.live(key, now).map(|p| p.deadline.map(|t| t - now)))
        })
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.change_expiration(key, at, true, |_| true)
    }
    fn native_update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Row<'_>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.update_value(key, &mut Some(f), false)
    }
    fn native_transaction<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Row<'_>]) -> io::Result<(Vec<TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.native_transaction_with_publish(keys, edit, || {})
    }

    fn native_transaction_with_publish<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Row<'_>]) -> io::Result<(Vec<TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.transaction_keys(
            keys,
            |rows, expired| {
                let (mut edits, out) = edit(rows)?;
                for (i, (row, change)) in rows.iter().zip(&mut edits).enumerate() {
                    if row.is_none()
                        && matches!(
                            change,
                            TransactionEdit::Value(Change::Keep) | TransactionEdit::Touch
                        )
                        && expired(i)
                    {
                        *change = Change::Delete.into();
                    }
                }
                Ok((edits, out))
            },
            published,
        )
    }

    fn native_transaction_lookup<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Row<'_>], &dyn Fn(usize) -> bool) -> io::Result<(Vec<TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.transaction_keys(keys, edit, || {})
    }

    #[cfg(feature = "key-watch")]
    fn native_observe_keys(&self, observer: &std::sync::Arc<crate::KeyObserver>) -> io::Result<()> {
        self.observe_keys(observer)
    }
}

impl TypedBackend for DiskStore {
    const ADOPTS_OWNED_VALUES: bool = false;

    fn read_bytes<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.native_read(key, f)
    }
    fn read_many_bytes<R>(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.native_read_many(keys, f)
    }
    fn put_bytes(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
        self.put_frame(
            || encode_put(key, value, Vec::new(), FRAME_HEADER_LEN),
            Clock::now(),
            &[(key, value)],
            None,
        )
    }
    fn contains_bytes(&self, key: &[u8]) -> io::Result<bool> {
        self.read(|index| Ok(index.live(key, Instant::now()).is_some()))
    }
    fn delete_bytes(&self, key: &[u8]) -> io::Result<bool> {
        self.remove_distinct(&[key]).map(|count| count != 0)
    }
    fn ttl_bytes(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.native_ttl(key)
    }
    fn expire_bytes(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.change_expiration(key, at, false, |_| true)
    }
    fn update_field_bytes<const N: usize>(
        &self,
        key: &[u8],
        offset: usize,
        edit: impl FnOnce(&mut [u8; N]) -> io::Result<()>,
    ) -> io::Result<bool> {
        let mut pending = Some(edit);
        let mut apply = |bytes: &mut [u8]| {
            let field = bytes
                .get_mut(offset..)
                .and_then(|b| b.first_chunk_mut())
                .ok_or(io::ErrorKind::InvalidData)?;
            pending.take().unwrap()(field)
        };
        let result = self.write_unindexed(&[key], |index, clock| {
            let Some(pos) = index.live(key, clock.mono) else {
                return Ok((vec![], false));
            };
            let mut bytes = pos.load(&index.file)?;
            apply(&mut bytes)?;
            let op = put_operation(key, &bytes, pos.deadline, || Ok(clock.times()))?;
            Ok((encode(&[op])?, true))
        });
        #[cfg(feature = "search")]
        if result.as_ref().is_err_and(order::deferred) {
            return self.native_indexed_update(key, WriteIntent::All, |row| {
                let Some(row) = row else {
                    return (Change::Keep, Ok(false));
                };
                let mut value = row.value.to_vec();
                if let Err(error) = apply(&mut value) {
                    return (Change::Keep, Err(error));
                }
                (
                    Change::Put {
                        value,
                        expires_at: row.expires_at,
                    },
                    Ok(true),
                )
            })?;
        }
        result
    }
    fn update_bytes<R, W: OwnedBytes>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Row<'_>) -> (Change<W>, R),
    ) -> io::Result<R> {
        let mut pending = Some(edit);
        let result = self.update_value(key, &mut pending, true);
        #[cfg(feature = "search")]
        if result.as_ref().is_err_and(order::deferred) {
            return self.native_indexed_update(key, WriteIntent::All, |row| {
                let (change, out) = pending.take().unwrap()(row);
                (change.map(Into::into), out)
            });
        }
        result
    }
    fn transaction_bytes<const N: usize, R, W: OwnedBytes>(
        &self,
        keys: [&[u8]; N],
        edit: impl FnOnce([Row<'_>; N]) -> ([Change<W>; N], R),
    ) -> io::Result<R> {
        distinct(keys.iter().copied())?;
        let mut pending = Some(edit);
        let mut returned = None;
        let result = self.write_unindexed(&keys, |index, clock| {
            let values = index.many(&keys, clock.mono)?;
            let rows = std::array::from_fn(|i| {
                values[i]
                    .as_ref()
                    .map(|(bytes, at)| EntryRef::borrowed(bytes.as_slice(), *at))
            });
            let (changes, result) = pending.take().unwrap()(rows);
            returned = Some(result);
            let mut ops = SmallVec::<[WalOp; 2]>::new();
            for (key, change) in keys.iter().zip(&changes) {
                if let Some(op) = operation(key, change, || Ok(clock.times()))? {
                    ops.push(op)
                }
            }
            Ok((encode(&ops)?, ()))
        });
        #[cfg(feature = "search")]
        if result.as_ref().is_err_and(order::deferred) {
            return self.native_indexed_transaction(&keys, |rows| {
                let (changes, out) = pending.take().unwrap()(std::array::from_fn(|i| rows[i]));
                let edits = changes
                    .into_iter()
                    .map(|change| TransactionEdit::Value(change.map(Into::into)))
                    .collect();
                Ok((edits, out))
            });
        }
        result?;
        Ok(returned.unwrap())
    }
}
