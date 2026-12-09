use super::NativeBackend;
use crate::{Change, EntryRef, MAX_WRITE_KEYS, PublishFirstStore, TooManyWriteKeys};
use std::{
    collections::BTreeMap,
    io,
    time::{Duration, Instant},
};

impl<const SYNC: bool> NativeBackend for PublishFirstStore<SYNC> {
    fn native_expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<bool>,
    ) -> io::Result<bool> {
        self.ordered_batch(&[key], |batch| {
            let entry = batch.entry(0);
            let accepted = accept(entry)? && entry.is_some();
            if accepted {
                batch.expire(0, at)?;
            }
            batch.finish_command()?;
            Ok(accepted)
        })
    }
    fn native_time_millis(&self) -> u64 {
        self.wall_time_millis()
    }
    fn native_entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.read_entry(key, read)
    }
    fn native_read<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.read(key, read)
    }
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.read_many_all(keys, read)
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.ttl(key)
    }
    fn native_update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.ordered_batch(&[key], |batch| {
            let (change, result) = edit(batch.entry(0));
            batch.set(0, change)?;
            batch.finish_command()?;
            Ok(result)
        })
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.ordered_batch(&[key], |batch| {
            let accepted = batch
                .entry(0)
                .is_some_and(|e| at.is_some() || e.expires_at.is_some());
            if accepted {
                batch.expire(0, at)?;
            }
            batch.finish_command()?;
            Ok(accepted)
        })
    }
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        if pairs.len() > MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                TooManyWriteKeys,
            ));
        }
        let final_values: BTreeMap<_, _> = pairs.iter().copied().collect();
        let keys: Vec<_> = final_values.keys().copied().collect();
        self.ordered_batch(&keys, |batch| {
            for (i, value) in final_values.values().enumerate() {
                batch.set(i, Change::set(value.to_vec()))?;
            }
            batch.finish_command()
        })
    }
}
