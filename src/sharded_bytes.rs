//! Autonomous sharded byte storage with per-shard memory admission and persistence.
pub use crate::byte_memory::snapshot::MemoryShard;
pub use nazo_shard_journal::{
    Config, EngineWith, FlushPolicy, MAX_RECORD_BYTES, Mode, ShardState, ShardStats, SnapshotRow,
    WriteError,
};

/// The incremental-snapshot deployment of the physical byte table.
pub type Engine = EngineWith<MemoryShard>;

/// Open a byte database with the default independent WAL and snapshot workers.
pub fn open(path: impl AsRef<std::path::Path>) -> std::io::Result<Engine> {
    Engine::open(path, Config::default())
}
