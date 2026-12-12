//! Borrowed reads keep shared guards on live rows. A due row takes the cold
//! write path, rechecks its deadline, and publishes its natural expiration once.
use super::{ByteStore, HashBytes, NEVER, Table, clock};
use crate::{EntryRef, MAX_READ_KEYS};
use std::{io, sync::atomic::Ordering, time::Instant};

impl ByteStore {
    pub(super) fn read_routed<R>(
        &self,
        hash: u64,
        key: &[u8],
        read: impl FnOnce(Option<&[u8]>) -> R,
    ) -> R {
        let shard = &self.shards[self.shard_id(hash)];
        let table = shard.table.read();
        let value = table.read(hash, key);
        if value.is_some()
            || shard.deadline_hint(key).load(Ordering::Relaxed) == NEVER
            || !self.lazy_expiry_enabled()
            || !table
                .deadline(hash, key)
                .is_some_and(|at| at.is_some_and(|at| at <= Instant::now()))
        {
            return read(value);
        }
        drop(table);
        self.reclaimed_entry(hash, key, None, |entry| read(entry.map(|e| e.value)))
    }

    pub(super) fn reclaimed_entry<R>(
        &self,
        hash: u64,
        key: &[u8],
        at: Option<Instant>,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> R {
        let mut table = self.shards[self.shard_id(hash)].table.write();
        let at = at.unwrap_or_else(Instant::now);
        let located = table.locate(hash, key, clock::fixed(&at));
        let mut retired = None;
        let result = if let Some((bucket, None)) = located
            && self.lazy_expiry_enabled()
            && table
                .deadline(hash, key)
                .is_some_and(|at| at.is_some_and(|at| at <= Instant::now()))
        {
            table.touch(key);
            retired = table.remove(bucket);
            self.note_search_catalog(key, None);
            read(None)
        } else {
            read(located.and_then(|(_, entry)| entry))
        };
        drop(table);
        drop(retired);
        result
    }

    fn snapshot_value<'a>(
        &self,
        table: &'a Table,
        hash: u64,
        key: &[u8],
        now: &mut impl FnMut() -> Instant,
        second: &mut Option<u32>,
        expired: &mut bool,
    ) -> Option<&'a [u8]> {
        let value = table.read_observed(
            hash,
            key,
            |access, i| access.observe_snapshot(i, second),
            &mut *now,
        );
        if value.is_none()
            && self.shards[self.shard_id(hash)]
                .deadline_hint(key)
                .load(Ordering::Relaxed)
                != NEVER
            && table
                .deadline(hash, key)
                .is_some_and(|at| at.is_some_and(|at| at <= now()))
        {
            *expired = true;
        }
        value
    }

    pub fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        if keys.len() > MAX_READ_KEYS {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "too many keys"));
        }
        self.read_many_all(keys, read)
    }

    /// Borrow an arbitrary key list under ordered guards, using a single time.
    /// Only a snapshot that contains a due row retries with exclusive guards.
    pub fn read_many_all<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        if let [key] = keys {
            return Ok(self.read(key, |value| read(&[value])));
        }
        let mut pending = Some(read);
        let result = self.read_many_borrowed(keys, |values, expired| {
            if expired && self.lazy_expiry_enabled() {
                None
            } else {
                Some(pending.take().unwrap()(values))
            }
        });
        Ok(result.unwrap_or_else(|| self.reclaimed_snapshot(keys, pending.take().unwrap())))
    }

    fn read_many_borrowed<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>], bool) -> R,
    ) -> R {
        if let &[left, right] = keys {
            let (left_hash, a) = self.write_route(left);
            let (right_hash, b) = self.write_route(right);
            let mut at = None;
            let mut now = clock::cached(&mut at);
            let snapshot = |l: &Table, r: &Table| {
                let mut second = None;
                let mut expired = false;
                let values = [
                    self.snapshot_value(l, left_hash, left, &mut now, &mut second, &mut expired),
                    self.snapshot_value(r, right_hash, right, &mut now, &mut second, &mut expired),
                ];
                read(&values, expired)
            };
            if a == b {
                let table = self.shards[a].table.read();
                return snapshot(&table, &table);
            }
            let first = self.shards[a.min(b)].table.read();
            let second = self.shards[a.max(b)].table.read();
            return if a < b {
                snapshot(&first, &second)
            } else {
                snapshot(&second, &first)
            };
        }
        if keys.len() <= 8 {
            return self.with_snapshot::<8, _>(keys, read);
        }
        if keys.len() <= MAX_READ_KEYS {
            return self.with_snapshot::<MAX_READ_KEYS, _>(keys, read);
        }
        let mut routes: Vec<_> = keys
            .iter()
            .enumerate()
            .map(|(index, key)| {
                let (hash, shard) = self.write_route(key);
                (shard, index, hash)
            })
            .collect();
        routes.sort_unstable_by_key(|r| r.0);
        let mut guards = Vec::with_capacity(keys.len().min(self.shards.len()));
        let mut positions = vec![0; keys.len()];
        for group in routes.chunk_by(|a, b| a.0 == b.0) {
            let position = guards.len();
            guards.push(self.shards[group[0].0].table.read());
            for row in group {
                positions[row.1] = position;
            }
        }
        let mut at = None;
        let mut now = clock::cached(&mut at);
        let mut second = None;
        let mut expired = false;
        let mut views = vec![None; keys.len()];
        for (_, index, hash) in routes {
            views[index] = self.snapshot_value(
                &guards[positions[index]],
                hash,
                keys[index],
                &mut now,
                &mut second,
                &mut expired,
            );
        }
        read(&views, expired)
    }

    fn with_snapshot<const N: usize, R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>], bool) -> R,
    ) -> R {
        let mut hashes = [0; N];
        for (slot, key) in hashes.iter_mut().zip(keys) {
            *slot = self.hash.hash_bytes(key);
        }
        let mut instant = None;
        let mut now = clock::cached(&mut instant);
        let mut second = None;
        let mut expired = false;
        let mut views = [None; N];
        if self.shards.len() == 1 && !keys.is_empty() {
            let table = self.shards[0].table.read();
            for (i, key) in keys.iter().enumerate() {
                views[i] = self.snapshot_value(
                    &table,
                    hashes[i],
                    key,
                    &mut now,
                    &mut second,
                    &mut expired,
                );
            }
            return read(&views[..keys.len()], expired);
        }
        let mut tables = [const { None }; N];
        let mut slots = [0; N];
        self.lock_snapshot_shards(&hashes[..keys.len()], &mut tables, &mut slots);
        for (i, key) in keys.iter().enumerate() {
            let table = tables[usize::from(slots[i])].as_ref().unwrap();
            views[i] =
                self.snapshot_value(table, hashes[i], key, &mut now, &mut second, &mut expired);
        }
        read(&views[..keys.len()], expired)
    }

    fn reclaimed_snapshot<R>(&self, keys: &[&[u8]], read: impl FnOnce(&[Option<&[u8]>]) -> R) -> R {
        let mut routes: Vec<_> = keys
            .iter()
            .enumerate()
            .map(|(index, key)| {
                let (hash, shard) = self.write_route(key);
                (shard, index, hash)
            })
            .collect();
        routes.sort_unstable_by_key(|r| r.0);
        let mut retired = Vec::new();
        let mut guards = Vec::with_capacity(keys.len().min(self.shards.len()));
        let mut positions = vec![0; keys.len()];
        for group in routes.chunk_by(|a, b| a.0 == b.0) {
            let position = guards.len();
            guards.push(self.shards[group[0].0].table.write());
            for row in group {
                positions[row.1] = position;
            }
        }
        let at = Instant::now();
        if self.lazy_expiry_enabled() {
            for &(_, index, hash) in &routes {
                let table = &mut guards[positions[index]];
                let key = keys[index];
                if let Some((bucket, None)) = table.locate(hash, key, clock::fixed(&at)) {
                    table.touch(key);
                    if let Some(value) = table.remove(bucket) {
                        retired.push(value);
                    }
                    self.note_search_catalog(key, None);
                }
            }
        }
        let mut views = vec![None; keys.len()];
        for (_, index, hash) in routes {
            views[index] = guards[positions[index]].read_at(hash, keys[index], clock::fixed(&at));
        }
        let result = read(&views);
        drop(guards);
        drop(retired);
        result
    }
}
