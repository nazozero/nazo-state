//! A shard's storage contract and a byte table with incremental snapshot capture.

use std::collections::{HashMap, hash_map::Entry};
use std::sync::Arc;

pub type Row = (Arc<[u8]>, Arc<Vec<u8>>);

/// All calls for a particular shard are serialized by its owner. Different
/// shards share no lock. Snapshot rows own their byte buffers, so the caller
/// can perform file I/O after releasing the shard.
///
/// A scan begins at exactly the state seen by `begin_snapshot`. Each key at
/// that cut must be returned once, even if writers subsequently remove or
/// replace it. There is at most one scan in progress per shard. Implementations
/// must bound each scan step by `limit` units of traversal; an entire table
/// scan under the shard's lock would stall writers. Implementations must keep
/// apply atomic and infallible, and must neither re-enter the engine nor do
/// blocking I/O while called under its shard lock.
pub trait ShardState: Default + Send + 'static {
    fn get(&self, key: &[u8]) -> Option<&[u8]>;
    fn apply(&mut self, key: Arc<[u8]>, value: Option<Arc<Vec<u8>>>);
    fn begin_snapshot(&mut self);
    /// Append owned rows to `out`, inspecting at most `limit` positions
    /// including any holes in the implementation. Return true on the last
    /// chunk (including an empty cut); repeated calls after that append no rows.
    /// The caller must supply a nonzero limit.
    fn snapshot_chunk(&mut self, limit: usize, out: &mut Vec<Row>) -> bool;
    /// Complete or abandon the active scan. Drop the result outside the shard
    /// lock, especially on error when many preserved values may still be held.
    fn end_snapshot(&mut self) -> impl Send + 'static;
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

/// Dense byte table. A logical deletion fills its hole with the last row.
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
pub struct MemoryShard {
    positions: HashMap<Arc<[u8]>, usize>,
    rows: Vec<Row>,
    cut: Option<Cut>,
}

impl ShardState for MemoryShard {
    fn get(&self, key: &[u8]) -> Option<&[u8]> {
        let slot = *self.positions.get(key)?;
        Some(self.rows[slot].1.as_slice())
    }

    fn apply(&mut self, key: Arc<[u8]>, value: Option<Arc<Vec<u8>>>) {
        if let Some(value) = value {
            match self.positions.entry(key) {
                Entry::Occupied(entry) => {
                    let slot = *entry.get();
                    if let Some(cut) = &mut self.cut {
                        cut.protect(slot, &self.rows);
                    }
                    self.rows[slot].1 = value;
                }
                Entry::Vacant(entry) => {
                    let slot = self.rows.len();
                    self.rows.push((Arc::clone(entry.key()), value));
                    entry.insert(slot);
                }
            }
        } else if let Some(slot) = self.positions.remove(key.as_ref()) {
            let last = self.rows.len() - 1;
            if let Some(cut) = &mut self.cut {
                cut.protect(slot, &self.rows);
                if slot != last {
                    cut.protect(last, &self.rows);
                }
            }
            self.rows.swap_remove(slot);
            if slot != last {
                *self.positions.get_mut(self.rows[slot].0.as_ref()).unwrap() = slot;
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
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{Mutex, mpsc};
    use std::thread;

    fn put(table: &mut MemoryShard, key: u8, value: u8) {
        table.apply(Arc::from([key]), Some(Arc::new(vec![value])));
    }

    fn remove(table: &mut MemoryShard, key: u8) {
        table.apply(Arc::from([key]), None);
    }

    fn sorted(rows: Vec<Row>) -> BTreeMap<u8, u8> {
        let mut result = BTreeMap::new();
        for (key, value) in rows {
            assert_eq!(result.insert(key[0], value[0]), None, "duplicate cut key");
        }
        result
    }

    #[test]
    fn cut_survives_dense_swaps_tail_reuse_and_repeated_overwrites() {
        let mut table = MemoryShard::default();
        for key in 0..8 {
            put(&mut table, key, key + 10);
        }
        table.begin_snapshot();
        let mut out = Vec::new();
        assert!(!table.snapshot_chunk(2, &mut out));
        // Moving an unscanned tail into an already captured slot still needs
        // to preserve the tail's old row.
        remove(&mut table, 0);
        remove(&mut table, 3);
        remove(&mut table, 5);
        put(&mut table, 8, 50);
        put(&mut table, 9, 51);
        put(&mut table, 0, 52);
        for _ in 0..10 {
            put(&mut table, 4, 53);
        }
        assert!(table.snapshot_chunk(usize::MAX, &mut out));
        drop(table.end_snapshot());
        assert_eq!(sorted(out), (0..8).map(|key| (key, key + 10)).collect());
        assert_eq!(table.get(&[0]), Some([52].as_slice()));
        assert_eq!(table.get(&[3]), None);
        assert_eq!(table.get(&[4]), Some([53].as_slice()));
    }

    #[test]
    fn random_edits_match_an_independent_cut_oracle() {
        let mut table = MemoryShard::default();
        let mut live = BTreeMap::new();
        let mut seed = 42u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for round in 0..256 {
            let expected = live.clone();
            table.begin_snapshot();
            let mut out = Vec::new();
            loop {
                for _ in 0..12 {
                    let n = next();
                    let key = (n % 63) as u8;
                    if n & 256 != 0 {
                        let value = (n >> 24) as u8;
                        put(&mut table, key, value);
                        live.insert(key, value);
                    } else {
                        remove(&mut table, key);
                        live.remove(&key);
                    }
                }
                let before = out.len();
                let chunk = (next() % 7 + 1) as usize;
                let complete = table.snapshot_chunk(chunk, &mut out);
                assert!(out.len() - before <= chunk);
                if complete {
                    break;
                }
            }
            assert_eq!(sorted(out), expected, "cut {round}");
            drop(table.end_snapshot());
            assert_eq!(table.rows.len(), live.len());
            for (&key, &value) in &live {
                assert_eq!(table.get(&[key]), Some([value].as_slice()));
            }
        }
    }

    #[test]
    fn worker_holds_output_rows_while_writer_updates_and_deletes() {
        let table = Mutex::new(MemoryShard::default());
        {
            let mut state = table.lock().unwrap();
            for key in 0..4 {
                put(&mut state, key, key);
            }
            state.begin_snapshot();
        }
        let (has_chunk, received_chunk) = mpsc::channel();
        let (finished, resume) = mpsc::channel();
        thread::scope(|scope| {
            let table = &table;
            let worker = scope.spawn(move || {
                let mut out = Vec::new();
                assert!(!table.lock().unwrap().snapshot_chunk(1, &mut out));
                has_chunk.send(()).unwrap();
                resume.recv().unwrap();
                assert!(table.lock().unwrap().snapshot_chunk(3, &mut out));
                let retired = table.lock().unwrap().end_snapshot();
                drop(retired);
                sorted(out)
            });
            received_chunk.recv().unwrap();
            {
                let mut state = table.lock().unwrap();
                remove(&mut state, 0);
                put(&mut state, 1, 9);
                remove(&mut state, 2);
                put(&mut state, 4, 12);
            }
            finished.send(()).unwrap();
            assert_eq!(worker.join().unwrap(), (0..4).map(|n| (n, n)).collect());
        });
    }

    #[test]
    fn abort_releases_saved_values_after_unlock_and_next_cut_starts_clean() {
        let table = Mutex::new(MemoryShard::default());
        let original = Arc::new(vec![42]);
        let weak = Arc::downgrade(&original);
        {
            let mut state = table.lock().unwrap();
            state.apply(Arc::from([1]), Some(original));
            state.begin_snapshot();
            put(&mut state, 1, 7);
        }
        let retired = table.lock().unwrap().end_snapshot();
        assert!(weak.upgrade().is_some());
        drop(retired);
        assert!(weak.upgrade().is_none());
        let mut state = table.lock().unwrap();
        state.begin_snapshot();
        let mut out = Vec::new();
        assert!(state.snapshot_chunk(1, &mut out));
        drop(state.end_snapshot());
        assert_eq!(sorted(out), [(1, 7)].into_iter().collect());
    }
}
