use super::{BackendStats, Profile};
use nazo_shard_persistence::{Config, Engine, Mode, WriteError};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub(super) struct Backend {
    engine: Engine,
    shards: usize,
    persistent: bool,
}

impl Backend {
    pub(super) fn open(path: &Path, arm: &str, p: Profile) -> Self {
        let mode = match arm {
            "default" | "rotate" | "pressure" | "shared" => Mode::AsyncWalAndSnapshot,
            "snapshot" => Mode::SnapshotOnly,
            "disabled" => Mode::Disabled,
            _ => panic!("unknown arm {arm}"),
        };
        let mut config = Config {
            shards: p.shards,
            mode,
            ..Config::default()
        };
        if matches!(arm, "rotate" | "pressure" | "shared") {
            config.snapshot_wal_bytes = p.rotation_bytes;
        }
        if arm == "snapshot" {
            config.snapshot_interval = Duration::from_millis(5);
        }
        if matches!(arm, "pressure" | "shared") {
            config.queue_capacity = 4;
        }
        Self {
            engine: Engine::open(path, config).unwrap(),
            shards: p.shards,
            persistent: arm != "disabled",
        }
    }

    pub(super) fn submit(&self, key: Vec<u8>, value: Vec<u8>) -> Result<(), ()> {
        match self.engine.try_put(key, value) {
            Ok(()) => Ok(()),
            Err(WriteError::Full) => Err(()),
            Err(e) => panic!("candidate write failed: {e:?}"),
        }
    }

    pub(super) fn submit_shared(&self, key: &Arc<[u8]>, value: &Arc<Vec<u8>>) -> Result<(), ()> {
        match self.engine.try_put_shared(key, value) {
            Ok(()) => Ok(()),
            Err(WriteError::Full) => Err(()),
            Err(e) => panic!("candidate write failed: {e:?}"),
        }
    }

    pub(super) fn expect(&self, key: &[u8], expected: &[u8]) {
        self.engine.read(key, |v| assert_eq!(v, Some(expected)));
    }

    pub(super) fn close(self) {
        self.engine.close().unwrap();
    }

    pub(super) fn os_drain(&self) {
        if self.persistent {
            for id in 0..self.shards {
                self.engine.drain_shard(id).unwrap();
            }
        }
    }

    pub(super) fn fence(&self) {
        if self.persistent {
            for id in 0..self.shards {
                self.engine.flush_shard(id).unwrap();
            }
        }
    }

    pub(super) fn persistent(&self) -> bool {
        self.persistent
    }
    pub(super) fn shard(&self, key: &[u8]) -> usize {
        self.engine.shard_for(key)
    }
    pub(super) fn stamp(&self, id: usize) -> u64 {
        self.engine.snapshot_tick(id)
    }
    pub(super) fn stats(&self) -> BackendStats {
        let mut stat = BackendStats::default();
        for i in 0..self.shards {
            let v = self.engine.stats(i);
            stat.snapshots += v.snapshots;
            stat.full += v.full;
            stat.wal_records += v.wal_records;
            stat.wal_syncs += v.wal_syncs;
            stat.pending += v.pending as u64;
            stat.peak_pending = stat.peak_pending.max(v.peak_pending as u64);
            stat.peak_pending_bytes = stat.peak_pending_bytes.max(v.peak_pending_bytes as u64);
        }
        stat
    }
}
