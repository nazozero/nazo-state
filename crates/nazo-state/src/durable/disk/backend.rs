//! Translate typed and native operations to the same byte transactions.
use super::super::{
    Bytes, Operation, WalOp, absolute_deadline, encode_put, encode_put_many, operation,
    put_operation,
};
use super::{Clock, DiskStore, FRAME_HEADER_LEN, encode, index::Row};
use crate::{
    Change, DuplicateKey, EntryRef, OwnedBytes, TransactionEdit, TypedBackend,
    native::NativeBackend,
};
use smallvec::SmallVec;
use std::io;
use std::time::{Duration, Instant};

fn distinct(keys: &[&[u8]]) -> io::Result<()> {
    let mut ordered = SmallVec::<[&[u8]; 4]>::from_slice(keys);
    ordered.sort_unstable();
    if ordered.windows(2).any(|p| p[0] == p[1]) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, DuplicateKey));
    }
    Ok(())
}

fn renewal(key: &[u8], len: usize, at: Option<Instant>, clock: Clock) -> io::Result<WalOp<'_>> {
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
    fn expiration(
        &self,
        key: &[u8],
        at: Option<Instant>,
        require_change: bool,
    ) -> io::Result<bool> {
        self.write(|index, clock| {
            let Some(pos) = index.live(key, clock.mono) else {
                return Ok((vec![], false));
            };
            if at.is_none() && pos.deadline.is_none() {
                return Ok((vec![], !require_change));
            }
            Ok((encode(&[renewal(key, pos.len, at, clock)?])?, true))
        })
    }

    fn batch<C, R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Row<'_>]) -> io::Result<(C, R)>,
        frame: impl FnOnce(&[Row<'_>], C, Clock) -> io::Result<Vec<u8>>,
    ) -> io::Result<R> {
        distinct(keys)?;
        // A rejected result or an unused callback may re-enter from Drop.
        let mut pending = Some(edit);
        let mut returned = None;
        self.write(|index, clock| {
            let values = index.many(keys, clock.mono)?;
            let rows: Vec<_> = values
                .iter()
                .map(|v| {
                    v.as_ref()
                        .map(|(b, at)| EntryRef::borrowed(b.as_slice(), *at))
                })
                .collect();
            let (changes, result) = pending.take().unwrap()(&rows)?;
            returned = Some(result);
            Ok((frame(&rows, changes, clock)?, ()))
        })?;
        Ok(returned.unwrap())
    }
}

impl NativeBackend for DiskStore {
    fn native_read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.native_entry(key, |entry| f(entry.map(|row| row.value)))
    }
    fn native_entry<R>(&self, key: &[u8], f: impl FnOnce(Row<'_>) -> R) -> io::Result<R> {
        // The snapshot belongs to this call. Release the guard before decoding.
        let mut bytes = SmallVec::new();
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
        let protection = SmallVec::<[bool; 64]>::from_elem(false, pairs.len());
        self.put_frame(encode_put_many(
            pairs,
            &protection,
            Vec::new(),
            FRAME_HEADER_LEN,
        )?)
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.read(|index| {
            let now = Instant::now();
            Ok(index.live(key, now).map(|p| p.deadline.map(|t| t - now)))
        })
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.expiration(key, at, true)
    }
    fn native_update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Row<'_>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.update_bytes(key, f)
    }
    fn native_transaction<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Row<'_>]) -> io::Result<(Vec<TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.batch(keys, edit, |rows, edits, clock| {
            TransactionEdit::validate(&edits, rows)?;
            let mut ops = SmallVec::<[WalOp; 2]>::new();
            for ((key, entry), edit) in keys.iter().zip(rows).zip(&edits) {
                match edit {
                    TransactionEdit::Value(change) => {
                        if let Some(op) = operation(key, change, || Ok(clock.times()))? {
                            ops.push(op);
                        }
                    }
                    TransactionEdit::Expiration(at) => {
                        ops.push(renewal(key, entry.unwrap().value.len(), *at, clock)?)
                    }
                    TransactionEdit::Touch => {}
                    _ => return Err(io::ErrorKind::Unsupported.into()),
                }
            }
            encode(&ops)
        })
    }
}

impl TypedBackend for DiskStore {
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
        self.put_frame(encode_put(key, value, Vec::new(), FRAME_HEADER_LEN)?)
    }
    fn contains_bytes(&self, key: &[u8]) -> io::Result<bool> {
        self.read(|index| Ok(index.live(key, Instant::now()).is_some()))
    }
    fn delete_bytes(&self, key: &[u8]) -> io::Result<bool> {
        self.write(|index, clock| {
            if index.live(key, clock.mono).is_none() {
                return Ok((vec![], false));
            }
            Ok((encode(&[Operation::Delete { key: Bytes(key) }])?, true))
        })
    }
    fn ttl_bytes(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.native_ttl(key)
    }
    fn expire_bytes(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.expiration(key, at, false)
    }
    fn update_field_bytes<const N: usize>(
        &self,
        key: &[u8],
        offset: usize,
        edit: impl FnOnce(&mut [u8; N]) -> io::Result<()>,
    ) -> io::Result<bool> {
        let mut pending = Some(edit);
        self.write(|index, clock| {
            let Some(pos) = index.live(key, clock.mono) else {
                return Ok((vec![], false));
            };
            let mut bytes = pos.load(&index.file)?;
            let field = bytes
                .get_mut(offset..)
                .and_then(|b| b.first_chunk_mut())
                .ok_or(io::ErrorKind::InvalidData)?;
            pending.take().unwrap()(field)?;
            let op = put_operation(key, &bytes, pos.deadline, || Ok(clock.times()))?;
            Ok((encode(&[op])?, true))
        })
    }
    fn update_bytes<R, W: OwnedBytes>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Row<'_>) -> (Change<W>, R),
    ) -> io::Result<R> {
        let mut pending = Some(edit);
        let mut returned = None;
        self.write(|index, clock| {
            let mut bytes = SmallVec::new();
            let row = index.entry(key, clock.mono, &mut bytes)?;
            let (change, result) = pending.take().unwrap()(row);
            returned = Some(result);
            let op = operation(key, &change, || Ok(clock.times()))?;
            Ok((encode(op.as_slice())?, ()))
        })?;
        Ok(returned.unwrap())
    }
    fn transaction_bytes<const N: usize, R, W: OwnedBytes>(
        &self,
        keys: [&[u8]; N],
        edit: impl FnOnce([Row<'_>; N]) -> ([Change<W>; N], R),
    ) -> io::Result<R> {
        self.batch(
            &keys,
            |rows| Ok(edit(rows.try_into().unwrap())),
            |_, changes, clock| {
                let mut ops = SmallVec::<[WalOp; 2]>::new();
                for (key, change) in keys.iter().zip(&changes) {
                    if let Some(op) = operation(key, change, || Ok(clock.times()))? {
                        ops.push(op);
                    }
                }
                encode(&ops)
            },
        )
    }
}
