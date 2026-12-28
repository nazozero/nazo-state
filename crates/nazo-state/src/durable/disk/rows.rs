//! One table for point lookups and cursor traversal. SCAN uses the same
//! hash prefixes as the resident engine, including across a table resize.
use super::index::Position;
use crate::byte_memory::{HashBytes, scan::visit_home};
use ahash::RandomState;
use hashbrown::HashTable;
use std::io;
use std::time::Instant;

type Row = (Box<[u8]>, Position);

#[derive(Default)]
pub(super) struct Rows {
    pub(super) hash: RandomState,
    pub(super) table: HashTable<Row>,
    // Sum of indexed key and value lengths, including unswept TTLs.
    pub(super) key_bytes: usize,
    pub(super) value_bytes: u64,
}

impl Rows {
    pub(super) fn get(&self, key: &[u8]) -> Option<&Position> {
        self.table
            .find(self.hash.hash_bytes(key), |r| &*r.0 == key)
            .map(|r| &r.1)
    }
    pub(super) fn get_mut(&mut self, key: &[u8]) -> Option<&mut Position> {
        self.table
            .find_mut(self.hash.hash_bytes(key), |r| &*r.0 == key)
            .map(|r| &mut r.1)
    }
    pub(super) fn insert(&mut self, key: Box<[u8]>, pos: Position) {
        self.key_bytes += key.len();
        self.value_bytes += pos.len as u64;
        self.table
            .insert_unique(self.hash.hash_bytes(&key), (key, pos), |r| {
                self.hash.hash_bytes(&r.0)
            });
    }
    pub(super) fn remove(&mut self, key: &[u8]) -> Option<Position> {
        let ((_, pos), _) = self
            .table
            .find_entry(self.hash.hash_bytes(key), |r| &*r.0 == key)
            .ok()?
            .remove();
        self.key_bytes -= key.len();
        self.value_bytes -= pos.len as u64;
        Some(pos)
    }
    pub(super) fn retain(&mut self, mut keep: impl FnMut(&[u8], &Position) -> bool) {
        self.table.retain(|(k, p)| {
            if keep(k, p) {
                return true;
            }
            self.key_bytes -= k.len();
            self.value_bytes -= p.len as u64;
            false
        });
    }

    pub(super) fn scan(
        &self,
        mut rank: u64,
        count: usize,
        mut visit: impl FnMut(&[u8], &Position) -> io::Result<bool>,
    ) -> io::Result<u64> {
        const END: u64 = 1 << 48;
        let buckets = self.table.num_buckets().clamp(1, 1 << (usize::BITS - 7)) as u64;
        let mask = buckets - 1;
        let stride = END / buckets;
        let now = Instant::now();
        for _ in 0..count.clamp(1, 64) {
            if rank >= END {
                return Ok(0);
            }
            let home = (rank << 16).reverse_bits() & mask;
            let mut more = true;
            visit_home(
                &self.table,
                &self.hash,
                home,
                mask,
                |(key, pos)| (key, &[], pos.deadline),
                |(key, _, deadline)| {
                    if deadline.is_none_or(|t| t > now) {
                        more &= visit(key, self.get(key).unwrap())?;
                    }
                    Ok(())
                },
            )?;
            rank = (rank | (stride - 1)) + 1;
            if !more {
                break;
            }
        }
        Ok(if rank >= END { 0 } else { rank })
    }
}
