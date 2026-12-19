//! Physical byte index with stable snapshot positions and shared payload ownership.
use super::{HashBytes, Table, table::SharedSlot};
use ahash::RandomState;
use nazo_shard_journal::{ShardState, SnapshotRow as Row};
use std::{collections::HashMap, sync::Arc, time::Instant};

fn slot_number(bytes: &[u8]) -> usize {
    usize::from_le_bytes(bytes.try_into().expect("physical slot width"))
}

struct Cut {
    cursor: usize,
    end: usize,
    previous: HashMap<usize, Row>,
}

impl Cut {
    fn protect(&mut self, slot: usize, rows: &[Row]) {
        if (self.cursor..self.end).contains(&slot) {
            self.previous
                .entry(slot)
                .or_insert_with(|| rows[slot].clone());
        }
    }
}

/// The ordinary physical byte table maps each live key to a dense scan position.
/// The row directory owns the key and value references shared by the WAL worker
/// and the snapshot writer. A logical deletion fills its hole with the last row.
///
/// Snapshot start stores only the cut length and a cursor. A still-unscanned
/// slot always contains its cut row either in `previous` or in the live array.
/// Swapping out a deleted row can affect two slots, so both are protected.
/// Previously removed tail slots already have old images if an insert reuses
/// them. At most one pair of shared references is retained per unscanned cut
/// slot, plus a chunk owned by the background writer. Prior payloads remain
/// alive while any of those references exist. Hash table and vector capacities
/// may retain their high-water marks. Scans visit dense logical rows only.
#[derive(Default)]
#[repr(align(64))]
pub struct MemoryShard {
    positions: Table<SharedSlot>,
    hash: RandomState,
    rows: Vec<Row>,
    cut: Option<Cut>,
}

impl ShardState for MemoryShard {
    fn get(&self, key: &[u8]) -> Option<&[u8]> {
        let encoded = self.positions.read(self.hash.hash_bytes(key), key)?;
        let slot = slot_number(encoded);
        Some(self.rows[slot].1.as_slice())
    }

    fn apply(&mut self, key: Arc<[u8]>, value: Option<Arc<Vec<u8>>>) {
        let hash = self.hash.hash_bytes(&key);
        let location = self
            .positions
            .locate(hash, &key, Instant::now)
            .map(|(bucket, entry)| {
                (
                    bucket,
                    slot_number(entry.expect("slot indexes have no deadline").value),
                )
            });
        if let Some(value) = value {
            if let Some((_, slot)) = location {
                if let Some(cut) = &mut self.cut {
                    cut.protect(slot, &self.rows);
                }
                self.rows[slot].1 = value;
            } else {
                let slot = self.rows.len();
                self.positions.insert_slot(&self.hash, hash, &key, slot);
                self.rows.push((key, value));
            }
        } else if let Some((bucket, slot)) = location {
            self.positions.remove(bucket);
            let last = self.rows.len() - 1;
            if let Some(cut) = &mut self.cut {
                cut.protect(slot, &self.rows);
                if slot != last {
                    cut.protect(last, &self.rows);
                }
            }
            self.rows.swap_remove(slot);
            if slot != last {
                let moved_key = &self.rows[slot].0;
                let moved_hash = self.hash.hash_bytes(moved_key);
                self.positions
                    .upsert(&self.hash, moved_hash, moved_key, &slot.to_le_bytes(), None);
            }
        }
    }

    fn begin_snapshot(&mut self) {
        assert!(self.cut.is_none(), "a shard snapshot is already active");
        self.cut = Some(Cut {
            cursor: 0,
            end: self.rows.len(),
            previous: HashMap::new(),
        });
    }

    fn snapshot_chunk(&mut self, limit: usize, out: &mut Vec<Row>) -> bool {
        assert!(limit > 0);
        let cut = self.cut.as_mut().expect("no active shard snapshot");
        let stop = cut.cursor.saturating_add(limit).min(cut.end);
        while cut.cursor < stop {
            let slot = cut.cursor;
            cut.cursor += 1;
            let row = cut
                .previous
                .remove(&slot)
                .unwrap_or_else(|| self.rows[slot].clone());
            out.push(row);
        }
        stop == cut.end
    }

    fn end_snapshot(&mut self) -> impl Send + 'static {
        self.cut.take()
    }
}

#[cfg(test)]
#[path = "../../tests/unit/byte_memory/snapshot.rs"]
mod tests;
