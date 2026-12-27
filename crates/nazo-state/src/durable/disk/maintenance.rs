//! Cold operations walk one consistent view and bypass the admission cache.
use super::DiskStore;
use crate::MemoryUsage;
use std::{io, sync::atomic::Ordering, time::Instant};

pub(super) const MIN_LOG: u64 = 64 * 1024 * 1024;

impl DiskStore {
    /// Encoded value bytes currently held by the read cache.
    pub fn cached_bytes(&self) -> usize {
        self.state.read().index.cached_bytes()
    }

    /// Evict cached copies without changing the log.
    pub fn purge_cache(&self) -> io::Result<()> {
        let mut state = self.state.write();
        state.healthy()?;
        let retired = state.index.purge_cache();
        drop(state);
        drop(retired);
        Ok(())
    }

    /// Wait for prior writes to finish. Every successful write is synchronous.
    pub fn durability_barrier(&self) -> io::Result<()> {
        self.state.upgradable_read().healthy().map(|_| ())
    }

    /// Estimated resident table, key and cache bytes. Excludes file-system pages
    /// and temporary snapshots held by readers.
    pub fn memory_usage(&self) -> io::Result<MemoryUsage> {
        self.read(|index| {
            let rows = &index.rows.table;
            let payload_bytes =
                rows.iter().map(|(k, _)| k.len()).sum::<usize>() + index.cached_bytes();
            let allocated_bytes = std::mem::size_of::<Self>()
                + rows.allocation_size()
                + payload_bytes
                + index.cache_overhead();
            let peak = self.peak.fetch_max(allocated_bytes, Ordering::Relaxed);
            Ok(MemoryUsage {
                allocated_bytes,
                payload_bytes,
                keys: rows.len(),
                peak_bytes: peak.max(allocated_bytes),
            })
        })
    }

    /// Count live user keys across logical databases, excluding reserved metadata.
    pub fn logical_key_count(&self) -> io::Result<usize> {
        self.read(|index| {
            let now = Instant::now();
            Ok(index
                .rows
                .table
                .iter()
                .filter(|(key, p)| (key.first() != Some(&0xff) || key.len() >= 9) && p.live(now))
                .count())
        })
    }

    /// Visit live records without evicting hot values. Do not re-enter from the visitor.
    pub fn visit_live_rows(
        &self,
        mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.read(|index| {
            let now = Instant::now();
            for (k, p) in index.rows.table.iter() {
                if p.live(now) {
                    visit(k, &p.load(&index.file)?)?;
                }
            }
            Ok(())
        })
    }

    /// Traverse a bounded number of hash prefixes per call. Zero starts or ends a scan.
    pub fn scan_keys(
        &self,
        cursor: u64,
        count: usize,
        mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        self.read(|index| {
            index
                .rows
                .scan(cursor, count, |key, p| visit(key, &p.load(&index.file)?))
        })
    }

    /// Inspect up to 128 buckets for expired rows. After sufficient log growth,
    /// compact only when obsolete data accounts for about half the file.
    pub fn sweep(&self) -> io::Result<()> {
        let Some(_compaction) = self.compaction.try_lock() else {
            return Ok(());
        };
        let mut state = self.state.write();
        state.healthy()?;
        state.index.sweep_expired(Instant::now());
        if state.end < state.check_at {
            return Ok(());
        }
        let state = parking_lot::RwLockWriteGuard::downgrade_to_upgradable(state);
        let now = Instant::now();
        let live: u64 = state
            .index
            .rows
            .table
            .iter()
            .filter(|(_, pos)| pos.live(now))
            .map(|(k, pos)| k.len() as u64 + pos.len as u64 + 32)
            .sum();
        if state.end > live.saturating_mul(2) {
            drop(state);
            // Only a successful installation resets the growth threshold.
            return self.rewrite();
        }
        let mut state = parking_lot::RwLockUpgradableReadGuard::upgrade(state);
        state.check_at = state.end.saturating_add(MIN_LOG.max(live / 2));
        Ok(())
    }
}
