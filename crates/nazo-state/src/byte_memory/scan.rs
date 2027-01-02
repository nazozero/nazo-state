//! Cold, stateless key traversal. The cursor partitions the hash space, not
//! the array of occupied buckets; resizing or moving a value between banks
//! never changes which prefix contains an existing key.
use super::{ByteStore, HashBytes};
use crate::time::Instant;
use ahash::RandomState;
use hashbrown::HashTable;
use std::io;

pub(super) type ScanRow<'a, V = [u8]> = (&'a [u8], &'a V, Option<Instant>);

// hashbrown 0.17.2 probes from the low usize bits and matches the
// top seven usize bits. The repository pins and tests this exact geometry.
const TAG_SHIFT: u32 = usize::BITS - 7;
const RANK_BITS: u32 = 48;
const RANK_END: u64 = 1 << RANK_BITS;

// A zero continuation ends this table. The caller owns the shard bits.
pub(crate) fn homes(mut rank: u64, buckets: usize) -> impl Iterator<Item = (u64, u64, u64)> {
    let buckets = buckets.clamp(1, 1 << TAG_SHIFT) as u64;
    let mask = buckets - 1;
    let stride = RANK_END / buckets;
    std::iter::from_fn(move || {
        if rank >= RANK_END {
            return None;
        }
        let home = (rank << 16).reverse_bits() & mask;
        // Finish the interval even if a table shrink crossed the cursor.
        rank = (rank | (stride - 1)) + 1;
        Some((home, mask, rank % RANK_END))
    })
}

pub(crate) fn visit_home<T, V: ?Sized>(
    table: &HashTable<T>,
    hash: &RandomState,
    home: u64,
    mask: u64,
    row: impl for<'a> Fn(&'a T) -> ScanRow<'a, V>,
    mut visit: impl FnMut(ScanRow<'_, V>) -> io::Result<()>,
) -> io::Result<()> {
    if table.is_empty() {
        return Ok(());
    }
    let mut check = |item: &T| {
        let parts = row(item);
        if hash.hash_bytes(parts.0) & mask == home {
            visit(parts)?;
        }
        Ok(())
    };
    if table.num_buckets() <= 32 || table.num_buckets() > 1 << TAG_SHIFT {
        return table.iter().try_for_each(check);
    }
    for tag in 0..128 {
        let probe = (tag << TAG_SHIFT) | (home & (table.num_buckets() - 1) as u64);
        table.iter_hash(probe).try_for_each(&mut check)?;
    }
    Ok(())
}

impl ByteStore {
    /// Borrow all live rows at a single instant without registering an index.
    /// The callback runs under shard read guards and must not reenter the store.
    pub fn visit_live_rows(
        &self,
        mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.visit_live_payloads(|key, value| visit(key, value.as_bytes()))
    }

    /// Visit live keys at one cut without encoding their values. The visitor
    /// holds shard read guards and must not re-enter this store.
    #[doc(hidden)]
    pub fn visit_live_keys(
        &self,
        visit: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.visit_live_payloads(|key, _| visit(key))
    }

    pub(crate) fn visit_live_payloads(
        &self,
        mut visit: impl FnMut(&[u8], super::SnapshotValue<'_>) -> io::Result<()>,
    ) -> io::Result<()> {
        let guards: Vec<_> = self.shards.iter().map(|s| s.table.read()).collect();
        let now = Instant::now();
        for table in guards {
            table.visit_payloads(|key, value, deadline, _| {
                if deadline.is_none_or(|t| t > now) {
                    visit(key, value)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
    /// Visit a bounded number of hash prefixes; cursor 0 starts a full iteration.
    /// Rows are borrowed under one shard's read guard. The callback must not
    /// re-enter the store. False stops after the current prefix, never within it.
    #[doc(hidden)]
    pub fn scan_keys(
        &self,
        cursor: u64,
        count: usize,
        visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        self.scan_prefixes::<true>(cursor, count, visit)
    }

    /// Same cursor and guard contract as scan_keys, without reading values.
    #[doc(hidden)]
    pub fn scan_keys_only(
        &self,
        cursor: u64,
        count: usize,
        mut visit: impl FnMut(&[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        self.scan_prefixes::<false>(cursor, count, |k, _| visit(k))
    }

    pub(super) fn scan_prefixes<const VALUE: bool>(
        &self,
        cursor: u64,
        count: usize,
        mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        let mut shard = (cursor & 0xffff) as usize;
        let mut rank = cursor >> 16;
        let now = Instant::now();
        let mut remaining = count.clamp(1, 64);
        while shard < self.shards.len() {
            let table = self.shards[shard].table.read();
            for (home, mask, next) in homes(rank, table.scan_buckets()) {
                let mut more = true;
                table.scan_home::<VALUE>(&self.hash, home, mask, |(key, value, expires)| {
                    if expires.is_none_or(|at| at > now) {
                        more &= visit(key, value)?;
                    }
                    Ok(())
                })?;
                remaining -= 1;
                if !more || remaining == 0 {
                    return if next != 0 {
                        Ok((next << 16) | shard as u64)
                    } else if shard + 1 < self.shards.len() {
                        Ok((shard + 1) as u64)
                    } else {
                        Ok(0)
                    };
                }
            }
            shard += 1;
            rank = 0;
        }
        Ok(0)
    }
}

#[cfg(feature = "search")]
impl ByteStore {
    /// Collect changes for secondary indexes at one read-consistent cut. The callback
    /// receives None before the live rows of each invalidated shard. Returning true
    /// tracks that document's expiry even when the shard receives no further writes.
    pub fn index_snapshot(
        &self,
        previous: &[crate::native::search::ShardStamp],
        visit: impl FnMut(usize, Option<crate::native::search::IndexDocument<'_>>) -> io::Result<bool>,
    ) -> io::Result<Vec<crate::native::search::ShardStamp>> {
        self.index_rows(previous, true, visit)
    }

    /// Borrow current bytes and deadlines for each invalidated shard at a single cut.
    pub fn index_entries(
        &self,
        previous: &[crate::native::search::ShardStamp],
        mut visit: impl FnMut(usize, Option<ScanRow<'_>>) -> io::Result<bool>,
    ) -> io::Result<Vec<crate::native::search::ShardStamp>> {
        self.index_rows(previous, false, |id, row| {
            visit(id, row.map(|row| (row.key, row.value, row.deadline)))
        })
    }

    fn index_rows(
        &self,
        previous: &[crate::native::search::ShardStamp],
        ordered: bool,
        mut visit: impl FnMut(
            usize,
            Option<crate::native::search::IndexDocument<'_>>,
        ) -> io::Result<bool>,
    ) -> io::Result<Vec<crate::native::search::ShardStamp>> {
        if previous.len() != self.shards.len() {
            let epochs = self.search_cache().shard_epochs(self.shards.len());
            for (id, shard) in self.shards.iter().enumerate() {
                if shard.table.read().watches.index_epoch() == 0 {
                    shard.table.write().watches.track_index(epochs, id);
                }
            }
        }
        let tables: Vec<_> = self.shards.iter().map(|s| s.table.read()).collect();
        let now = Instant::now();
        let wall_ms = if ordered {
            crate::time::SystemTime::now()
                .duration_since(crate::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
                .min(u64::MAX as u128) as u64
        } else {
            0
        };
        let mut snapshot = ordered.then(|| {
            crate::native::search::order::Snapshot::new(wall_ms, Some(self.search_cache()))
        });
        let mut next = Vec::with_capacity(tables.len());
        for (id, table) in tables.iter().enumerate() {
            let epoch = table.watches.index_epoch();
            if let Some(stamp) = previous.get(id)
                && epoch != 0
                && stamp.epoch == epoch
                && stamp.deadline.is_none_or(|at| at > now)
            {
                next.push(*stamp);
                continue;
            }
            visit(id, None)?;
            let mut deadline = None;
            table.visit_payloads(|key, value, until, _| {
                if until.is_some_and(|at| at <= now) {
                    return Ok(());
                }
                let value = value.as_bytes();
                let (value, field_deadline) = if let Some(snapshot) = &mut snapshot {
                    snapshot.value(key, value, |source| {
                        let h = self.hash.hash_bytes(source);
                        let _peek = super::AccessNoTouch::enter();
                        tables[self.shard_id(h)].read_at(h, source, || now)
                    })?
                } else {
                    (std::borrow::Cow::Borrowed(value), None)
                };
                let expires = until
                    .into_iter()
                    .chain(field_deadline.and_then(|ms| {
                        now.checked_add(std::time::Duration::from_millis(
                            ms.saturating_add(1).saturating_sub(wall_ms),
                        ))
                    }))
                    .min();
                if visit(
                    id,
                    Some(crate::native::search::IndexDocument {
                        key,
                        value: &value,
                        deadline: until,
                        field_deadline,
                    }),
                )? && let Some(at) = expires
                {
                    deadline = Some(deadline.map_or(at, |old: Instant| old.min(at)));
                }
                Ok(())
            })?;
            next.push(crate::native::search::ShardStamp { epoch, deadline });
        }
        Ok(next)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/byte_memory/scan.rs"]
mod tests;
