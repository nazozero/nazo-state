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
            let (cached, overhead) = index.cache_usage();
            let payload_bytes = index.rows.key_bytes + cached;
            let allocated_bytes =
                std::mem::size_of::<Self>() + rows.allocation_size() + payload_bytes + overhead;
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

    /// Inspect up to 128 buckets. Recheck the dead fraction on expiry even
    /// if no writes have grown the log since the previous check.
    pub fn sweep(&self) -> io::Result<()> {
        let Some(_compaction) = self.compaction.try_lock() else {
            return Ok(());
        };
        let mut state = self.state.write();
        state.healthy()?;
        let before = state.index.rows.table.len();
        state.index.sweep_expired(Instant::now());
        let rows = &state.index.rows;
        if state.end < state.check_at && before == rows.table.len() {
            return Ok(());
        }
        // Unswept rows conservatively count as live until their turn.
        let live = rows.key_bytes as u64 + rows.value_bytes + rows.table.len() as u64 * 32;
        if state.end > live.saturating_mul(2) {
            state.check_at = state.end; // Retry a failed rewrite without new writes.
            drop(state);
            return self.rewrite();
        }
        state.check_at = state.end.saturating_add(MIN_LOG.max(live / 2));
        Ok(())
    }
}
