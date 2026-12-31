//! Borrowed reads keep shared guards on live rows. A due row takes the cold
//! write path, rechecks its deadline, and publishes its natural expiration once.
use super::{ByteStore, HashBytes, NEVER, Table, clock};
use crate::time::Instant;
use crate::{EntryRef, MAX_READ_KEYS};
use std::{io, sync::atomic::Ordering};

type SnapshotVisit<'a> = dyn FnMut(&[Option<&[u8]>]) + 'a;
type SnapshotExpiredVisit<'a> = dyn FnMut(&[Option<&[u8]>], bool) + 'a;

// A shared snapshot can be retried under exclusive guards. Delay its LFU
// observations until we know which attempt is visible to the caller.
struct SnapshotAccess<'a> {
    expired: bool,
    deferred: Option<smallvec::SmallVec<[super::access::AccessRef<'a>; 8]>>,
}

impl<'a> SnapshotAccess<'a> {
    fn new(store: &ByteStore) -> Self {
        let defer = store.access.enabled()
            && store.ever_had_deadline.load(Ordering::Acquire)
            && store.access.config().mode == super::AccessMode::Lfu;
        Self {
            expired: false,
            deferred: defer.then(smallvec::SmallVec::new),
        }
    }

    fn retry(self, store: &ByteStore) -> bool {
        if self.expired && store.lazy_expiry_enabled() {
            return true;
        }
        if let Some(cells) = self.deferred {
            for cell in cells {
                cell.read_touch();
            }
        }
        false
    }

    #[inline]
    fn value<const VALUE: bool>(
        &mut self,
        table: &'a Table,
        hash: u64,
        key: &[u8],
        now: &mut impl FnMut() -> Instant,
    ) -> Option<&'a [u8]> {
        if let Some(cells) = &mut self.deferred {
            let bucket = table.find(hash, key)?;
            if table.bucket_deadline(bucket).is_some_and(|d| d <= now()) {
                self.expired = true;
                return None;
            }
            if let Some(cell) = table.access_ref(bucket) {
                cells.push(cell);
            }
            return Some(if VALUE {
                table.physical_entry(bucket).value
            } else {
                &[]
            });
        }
        // Lookup requests time only for a matched row with a deadline.
        let mut dated = false;
        let value = table.lookup_at::<VALUE>(hash, key, || {
            dated = true;
            now()
        });
        self.expired |= dated && value.is_none();
        value
    }
}

struct SnapshotRoutes {
    shards: Vec<usize>,
    // Sorted by shard. First field indexes the guards, second the original keys.
    rows: Vec<(usize, usize, u64)>,
}

impl ByteStore {
    #[inline]
    pub(super) fn reclaim_miss(
        &self,
        table: &Table,
        hash: u64,
        key: &[u8],
        permanent: bool,
    ) -> bool {
        !permanent
            && self.lazy_expiry_enabled()
            && table
                .deadline(hash, key)
                .flatten()
                .is_some_and(|at| at <= Instant::now())
    }

    #[cold]
    fn snapshot_routes(&self, keys: &[&[u8]]) -> SnapshotRoutes {
        let mut rows: Vec<_> = keys
            .iter()
            .enumerate()
            .map(|(index, key)| {
                let (hash, shard) = self.write_route(key);
                (shard, index, hash)
            })
            .collect();
        rows.sort_unstable_by_key(|r| r.0);
        let mut shards = Vec::with_capacity(keys.len().min(self.shards.len()));
        for row in &mut rows {
            if shards.last() != Some(&row.0) {
                shards.push(row.0);
            }
            row.0 = shards.len() - 1;
        }
        SnapshotRoutes { shards, rows }
    }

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
            || !self.reclaim_miss(
                &table,
                hash,
                key,
                shard.deadline_hint(key).load(Ordering::Relaxed) == NEVER,
            )
        {
            return read(value);
        }
        drop(table);
        self.reclaimed_entry(hash, key, None, |entry, _| read(entry.map(|e| e.value)))
    }

    pub(super) fn reclaim_expired_locked(
        &self,
        table: &mut Table,
        key: &[u8],
        bucket: super::table::Bucket,
    ) -> Option<super::table::RetiredPayload> {
        if !self.lazy_expiry_enabled() {
            return None;
        }
        table.touch(key);
        let retired = table.remove(bucket);
        self.note_search_catalog(key, None);
        retired
    }

    pub(super) fn reclaimed_entry<R>(
        &self,
        hash: u64,
        key: &[u8],
        at: Option<Instant>,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>, Instant) -> R,
    ) -> R {
        let mut table = self.shards[self.shard_id(hash)].table.write();
        let at = at.unwrap_or_else(Instant::now);
        let located = table.locate(hash, key, clock::fixed(&at));
        let mut retired = None;
        let result = if let Some((bucket, None)) = located
            && table
                .deadline(hash, key)
                .is_some_and(|at| at.is_some_and(|at| at <= Instant::now()))
        {
            retired = self.reclaim_expired_locked(&mut table, key, bucket);
            read(None, at)
        } else {
            read(located.and_then(|(_, entry)| entry), at)
        };
        drop(table);
        drop(retired);
        result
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
        self.snapshot_many::<true, _>(keys, read)
    }

    /// Count live keys, including duplicates, at a single snapshot time.
    pub fn count_existing(&self, keys: &[&[u8]]) -> io::Result<usize> {
        self.snapshot_many::<false, _>(keys, |values| values.iter().flatten().count())
    }

    fn snapshot_many<const VALUE: bool, R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        if VALUE && let [key] = keys {
            return Ok(self.read(key, |value| read(&[value])));
        }
        let _access_clock = self
            .access
            .enabled()
            .then(super::access::ClockGuard::enter_if_uncached);
        let routes = (keys.len() > MAX_READ_KEYS).then(|| self.snapshot_routes(keys));
        match self.read_many_borrowed::<VALUE, _>(keys, routes.as_ref(), |values, expired| {
            if expired { Err(read) } else { Ok(read(values)) }
        }) {
            Ok(value) => Ok(value),
            Err(read) => {
                let mut read = Some(read);
                let mut out = None;
                let routes = routes.unwrap_or_else(|| self.snapshot_routes(keys));
                self.reclaimed_snapshot_dyn::<VALUE>(keys, &routes, &mut |values| {
                    out = Some(read.take().unwrap()(values));
                });
                Ok(out.unwrap())
            }
        }
    }

    fn read_many_borrowed<const VALUE: bool, R>(
        &self,
        keys: &[&[u8]],
        routes: Option<&SnapshotRoutes>,
        read: impl FnOnce(&[Option<&[u8]>], bool) -> R,
    ) -> R {
        if let &[left, right] = keys {
            let (left_hash, a) = self.write_route(left);
            let (right_hash, b) = self.write_route(right);
            let mut at = None;
            let mut now = clock::cached(&mut at);
            let snapshot = |l: &Table, r: &Table| {
                let mut access = SnapshotAccess::new(self);
                let values = [
                    access.value::<VALUE>(l, left_hash, left, &mut now),
                    access.value::<VALUE>(r, right_hash, right, &mut now),
                ];
                read(&values, access.retry(self))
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
            return self.with_snapshot::<VALUE, 8, _>(keys, read);
        }
        if keys.len() <= MAX_READ_KEYS {
            return self.with_snapshot::<VALUE, MAX_READ_KEYS, _>(keys, read);
        }
        let mut read = Some(read);
        let mut out = None;
        self.read_many_large_dyn::<VALUE>(keys, routes.unwrap(), &mut |values, expired| {
            out = Some(read.take().unwrap()(values, expired));
        });
        out.unwrap()
    }

    #[cold]
    #[inline(never)]
    fn read_many_large_dyn<const VALUE: bool>(
        &self,
        keys: &[&[u8]],
        routes: &SnapshotRoutes,
        read: &mut SnapshotExpiredVisit<'_>,
    ) {
        let guards: Vec<_> = routes
            .shards
            .iter()
            .map(|&id| self.shards[id].table.read())
            .collect();
        let mut at = None;
        let mut now = clock::cached(&mut at);
        let mut access = SnapshotAccess::new(self);
        let mut views = vec![None; keys.len()];
        for &(pos, index, hash) in &routes.rows {
            views[index] = access.value::<VALUE>(&guards[pos], hash, keys[index], &mut now);
        }
        read(&views, access.retry(self));
    }

    #[inline]
    fn with_snapshot<const VALUE: bool, const N: usize, R>(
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
        let mut views = [None; N];
        if self.shards.len() == 1 && !keys.is_empty() {
            let table = self.shards[0].table.read();
            let mut access = SnapshotAccess::new(self);
            for (i, key) in keys.iter().enumerate() {
                views[i] = access.value::<VALUE>(&table, hashes[i], key, &mut now);
            }
            return read(&views[..keys.len()], access.retry(self));
        }
        let mut tables = [const { None }; N];
        let mut slots = [0; N];
        self.lock_snapshot_shards(&hashes[..keys.len()], &mut tables, &mut slots);
        let mut access = SnapshotAccess::new(self);
        for (i, key) in keys.iter().enumerate() {
            let table = tables[usize::from(slots[i])].as_ref().unwrap();
            views[i] = access.value::<VALUE>(table, hashes[i], key, &mut now);
        }
        read(&views[..keys.len()], access.retry(self))
    }

    #[cold]
    #[inline(never)]
    fn reclaimed_snapshot_dyn<const VALUE: bool>(
        &self,
        keys: &[&[u8]],
        routes: &SnapshotRoutes,
        read: &mut SnapshotVisit<'_>,
    ) {
        let mut retired = Vec::new();
        let mut guards: Vec<_> = routes
            .shards
            .iter()
            .map(|&id| self.shards[id].table.write())
            .collect();
        let at = Instant::now();
        if self.lazy_expiry_enabled() {
            for &(pos, index, hash) in &routes.rows {
                let table = &mut guards[pos];
                let key = keys[index];
                if table
                    .deadline(hash, key)
                    .flatten()
                    .is_some_and(|deadline| deadline <= at)
                    && let Some(bucket) = table.find(hash, key)
                {
                    table.touch(key);
                    if let Some(value) = table.remove(bucket) {
                        retired.push(value);
                    }
                    self.note_search_catalog(key, None);
                }
            }
        }
        let mut views = vec![None; keys.len()];
        for &(pos, index, hash) in &routes.rows {
            views[index] = guards[pos].lookup_at::<VALUE>(hash, keys[index], clock::fixed(&at));
        }
        read(&views);
        drop(guards);
        drop(retired);
    }
}
