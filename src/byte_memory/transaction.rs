//! Publication and snapshot primitives shared by volatile and journaled byte operations.
use super::{ByteStore, HashBytes, Table};
use crate::{Change, DuplicateKey, EntryRef};
use parking_lot::RwLock;
use smallvec::SmallVec;
use std::{io, time::Instant};

/// Cached route for repeated reads of the same immutable key.
#[derive(Copy, Clone)]
pub struct BytePreparedRead<'a> {
    table: &'a RwLock<Table>,
    key: &'a [u8],
    hash: u64,
}

impl BytePreparedRead<'_> {
    pub fn read<R>(&self, f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        f(self.table.read().read(self.hash, self.key))
    }
}

#[cfg(feature = "persistence")]
pub(super) type SnapshotRow<'a> = (&'a [u8], &'a [u8], Option<Instant>);

impl ByteStore {
    pub fn shard_count(&self) -> usize {
        self.shards.len()
    }

    pub fn resident_len(&self) -> usize {
        self.shards.iter().map(|s| s.table.read().len()).sum()
    }

    pub(crate) fn write_route(&self, key: &[u8]) -> (u64, usize) {
        let hash = self.hash.hash_bytes(key);
        (hash, self.shard_id(hash))
    }

    #[cfg(all(feature = "persistence", target_os = "linux"))]
    pub(crate) fn write_table(&self, id: usize) -> &RwLock<Table> {
        &self.shards[id].table
    }

    pub fn prepare_read<'a>(&'a self, key: &'a [u8]) -> BytePreparedRead<'a> {
        let (hash, id) = self.write_route(key);
        BytePreparedRead {
            table: &self.shards[id].table,
            key,
            hash,
        }
    }

    /// Declare distinct keys and atomically publish the callback's staged changes.
    /// All entries observe one time after every required shard has been locked.
    pub fn transaction<const N: usize, R>(
        &self,
        keys: [&[u8]; N],
        f: impl FnOnce([Option<EntryRef<'_, [u8]>>; N]) -> ([Change<Vec<u8>>; N], R),
    ) -> io::Result<R> {
        self.try_transaction(&keys, |entries| {
            let (changes, result) = f(std::array::from_fn(|i| entries[i]));
            Ok((changes, result))
        })
    }

    pub(crate) fn try_transaction<R, C>(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(C, R)>,
    ) -> io::Result<R>
    where
        C: AsRef<[Change<Vec<u8>>]> + IntoIterator<Item = Change<Vec<u8>>>,
    {
        // Sort before acquiring guards. Equal hashes still require full byte equality.
        let routes: SmallVec<[_; 4]> = keys.iter().map(|key| self.write_route(key)).collect();
        let mut order: SmallVec<[_; 4]> = (0..keys.len()).collect();
        order.sort_unstable_by_key(|&i| (routes[i].1, routes[i].0, keys[i]));
        if order.windows(2).any(|p| keys[p[0]] == keys[p[1]]) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, DuplicateKey));
        }
        let mut locks: SmallVec<[_; 4]> =
            SmallVec::with_capacity(keys.len().min(self.shards.len()));
        let mut positions = SmallVec::<[usize; 4]>::from_elem(0, keys.len());
        for group in order.chunk_by(|&a, &b| routes[a].1 == routes[b].1) {
            let pos = locks.len();
            locks.push(self.shards[routes[group[0]].1].table.write());
            for &i in group {
                positions[i] = pos;
            }
        }
        let mut now = None;
        let entries: SmallVec<[_; 4]> = keys
            .iter()
            .enumerate()
            .map(|(i, key)| {
                locks[positions[i]]
                    .locate(routes[i].0, key, || *now.get_or_insert_with(Instant::now))
                    .and_then(|(_, e)| e)
            })
            .collect();
        let (changes, out) = f(&entries)?;
        drop(entries);
        if changes.as_ref().len() != keys.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "wrong transaction change count",
            ));
        }
        let mut retired: SmallVec<[_; 4]> = SmallVec::new();
        for (i, change) in changes.into_iter().enumerate() {
            if matches!(change, Change::Keep) {
                continue;
            }
            let (hash, shard) = routes[i];
            let t = &mut locks[positions[i]];
            // A prior write to this shard can relocate rows, including across banks.
            let bucket = t.find(hash, keys[i]);
            let old = match change {
                Change::Delete => bucket.and_then(|b| t.remove(b)),
                Change::Put { value, expires_at } => {
                    let old = t.put_owned(&self.hash, hash, bucket, keys[i], value, expires_at);
                    self.note(&self.shards[shard], expires_at);
                    old
                }
                Change::Keep => unreachable!(),
            };
            if let Some(old) = old {
                retired.push(old);
            }
        }
        drop(locks);
        drop(retired);
        Ok(out)
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn with_locked_tables<R>(
        &self,
        f: impl FnOnce(&[parking_lot::RwLockWriteGuard<'_, Table>]) -> R,
    ) -> R {
        let tables: Vec<_> = self.shards.iter().map(|s| s.table.write()).collect();
        f(&tables)
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn exchange_committed(
        &self,
        key: &[u8],
        change: Change<Vec<u8>>,
        commit: impl FnOnce(&Change<Vec<u8>>) -> io::Result<()>,
    ) -> io::Result<Option<Vec<u8>>> {
        let (h, shard) = self.write_route(key);
        let s = &self.shards[shard];
        let mut table = s.table.write();
        let located = table.locate(h, key, Instant::now);
        let live = located.is_some_and(|(_, e)| e.is_some());
        let pos = located.map(|(b, _)| b);
        commit(&change)?;
        let old = match change {
            Change::Keep => return Ok(None),
            Change::Delete => match pos {
                Some(b) if live => Some(table.take_live_at(b)),
                Some(b) => table.remove(b),
                None => None,
            },
            Change::Put { value, expires_at } => {
                let old = table.exchange_at(&self.hash, h, pos, key, value, expires_at);
                self.note(s, expires_at);
                old
            }
        };
        drop(table);
        Ok(if live { old } else { None })
    }

    #[cfg(all(feature = "persistence", target_os = "linux"))]
    pub(crate) fn publish_put(
        &self,
        table: &mut Table,
        h: u64,
        key: &[u8],
        value: Vec<u8>,
        bucket: Option<super::table::Bucket>,
    ) -> Option<Vec<u8>> {
        table.exchange_at(&self.hash, h, bucket, key, value, None)
    }
}
