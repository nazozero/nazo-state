//! Cold, stateless key traversal. The cursor partitions the hash space, not
//! the array of occupied buckets; resizing or moving a value between banks
//! never changes which prefix contains an existing key.
use super::{ByteStore, HashBytes};
use ahash::RandomState;
use hashbrown::HashTable;
use std::{io, time::Instant};

pub(super) type ScanRow<'a> = (&'a [u8], &'a [u8], Option<Instant>);

// hashbrown 0.17.2 probes from the low usize bits and matches the
// top seven usize bits. The repository pins and tests this exact geometry.
const TAG_SHIFT: u32 = usize::BITS - 7;
const RANK_BITS: u32 = 48;
const RANK_END: u64 = 1 << RANK_BITS;

pub(super) fn visit_home<T>(
    table: &HashTable<T>,
    hash: &RandomState,
    home: u64,
    mask: u64,
    row: impl for<'a> Fn(&'a T) -> ScanRow<'a>,
    mut visit: impl FnMut(ScanRow<'_>) -> io::Result<()>,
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
    #[cfg(any(feature = "persistence", feature = "search"))]
    pub fn visit_live_rows(
        &self,
        mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let guards: Vec<_> = self.shards.iter().map(|s| s.table.read()).collect();
        let now = Instant::now();
        for table in guards {
            table.visit_rows(|(key, value, deadline)| {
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
        mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        let mut shard = (cursor & 0xffff) as usize;
        let mut rank = cursor >> 16;
        let now = Instant::now();
        let mut remaining = count.clamp(1, 64);
        while shard < self.shards.len() {
            let table = self.shards[shard].table.read();
            let buckets = table.scan_buckets().min(1 << TAG_SHIFT);
            let mask = (buckets - 1) as u64;
            let stride = RANK_END / buckets as u64;
            while rank < RANK_END {
                let home = (rank << 16).reverse_bits() & mask;
                let mut more = true;
                table.scan_home(&self.hash, home, mask, |(key, value, expires)| {
                    if expires.is_none_or(|at| at > now) {
                        more &= visit(key, value)?;
                    }
                    Ok(())
                })?;
                // Move to the end of this interval. If a shrink crossed the
                // previous cursor we may repeat rows, but never move backward.
                rank = (rank | (stride - 1)) + 1;
                remaining -= 1;
                if !more || remaining == 0 {
                    return if rank < RANK_END {
                        Ok((rank << 16) | shard as u64)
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
            for shard in &self.shards {
                if ordered {
                    shard.table.write().watches.track_order();
                } else if shard.table.read().watches.index_epoch() == 0 {
                    shard.table.write().watches.track_index();
                }
            }
        }
        // Retire only absent keys. Live documents keep their original publication
        // sequence even when one index or replication reader advances sooner.
        if ordered {
            for shard in &self.shards {
                let prune = {
                    let table = shard.table.read();
                    table.watches.order_count() > table.len().saturating_mul(2).max(16)
                };
                if prune {
                    let mut table = shard.table.write();
                    let now = Instant::now();
                    let retired = table
                        .watches
                        .order_keys()
                        .filter(|key| {
                            table
                                .locate(self.hash.hash_bytes(key), key, || now)
                                .is_none_or(|(_, row)| row.is_none())
                        })
                        .map(<[u8]>::to_vec)
                        .collect::<Vec<_>>();
                    for key in retired {
                        table.watches.forget_index_key(&key);
                    }
                }
            }
        }
        let tables: Vec<_> = self.shards.iter().map(|s| s.table.read()).collect();
        let now = Instant::now();
        let wall_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .min(u64::MAX as u128) as u64;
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
            table.visit_rows(|(key, value, until)| {
                let field_deadline = if ordered {
                    crate::native::hash_field_deadline(value, wall_ms)?
                } else {
                    None
                };
                let expires = until
                    .into_iter()
                    .chain(field_deadline.and_then(|ms| {
                        now.checked_add(std::time::Duration::from_millis(
                            ms.saturating_add(1).saturating_sub(wall_ms),
                        ))
                    }))
                    .min();
                if until.is_none_or(|at| at > now)
                    && visit(
                        id,
                        Some(crate::native::search::IndexDocument {
                            key,
                            value,
                            deadline: until,
                            field_deadline,
                            sequence: if ordered {
                                table.watches.index_sequence(key)?
                            } else {
                                0
                            },
                        }),
                    )?
                    && let Some(at) = expires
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
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn covers_continuously_live_keys_during_growth_shrink_and_bank_movement() {
        for shards in [1, 32] {
            let store = ByteStore::new(shards);
            let stable: Vec<_> = (0..700u32)
                .map(|i| {
                    let mut key = if i % 3 == 0 { vec![0xff; 80] } else { vec![] };
                    key.extend_from_slice(&i.to_le_bytes());
                    key
                })
                .collect();
            let extra = |i: u32| [b"transient".as_slice(), &i.to_le_bytes()].concat();
            for (i, k) in stable.iter().enumerate() {
                store.set(k, if i % 3 == 1 { &[0; 512] } else { b"s" });
            }
            store
                .put(b"expired", b"hidden", Some(Instant::now()))
                .unwrap();
            let mut cursor = 0;
            let mut seen = BTreeSet::new();
            let mut next_count = 0;
            loop {
                let next = store
                    .scan_keys(cursor, [1, 7, 31, 64][next_count % 4], |key, _| {
                        assert_ne!(key, b"expired");
                        seen.insert(key.to_vec());
                        Ok(true)
                    })
                    .unwrap();
                next_count += 1;
                assert!(next_count < 4096);
                match next_count {
                    1 => (0..2800).for_each(|i| store.set(&extra(i), b"grow")),
                    4 => stable
                        .iter()
                        .step_by(2)
                        .for_each(|k| store.set(k, &[7; 700])),
                    9 => {
                        (0..2800).for_each(|i| {
                            store.delete(&extra(i)).unwrap();
                        });
                        store.shrink_to_fit();
                    }
                    _ => {}
                }
                if next == 0 {
                    break;
                }
                cursor = next;
            }
            assert!(stable.iter().all(|k| seen.contains(k)));
        }
    }
}
