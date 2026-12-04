//! Autonomous byte shards. Mutation success means visible in memory. Each shard
//! recovers its own prefix; no cross-shard transaction or persistence ordering.
//! See README.md and FORMAT.md for overload, shutdown and recovery semantics.
mod checkpoint;
mod disk;
mod memory;
mod worker;

#[cfg(not(target_pointer_width = "64"))]
compile_error!("nazo-shard-persistence requires a 64-bit target");

use disk::Disk;
pub use disk::MAX_RECORD_BYTES;
pub use memory::{MemoryShard, Row as SnapshotRow, ShardState};
use parking_lot::{Condvar, Mutex};
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    AsyncWalAndSnapshot,
    SnapshotOnly,
    Disabled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlushPolicy {
    /// Flush writes to the OS in batches and synchronize dirty data about once a second.
    EverySec,
    /// Synchronize after at least this many new WAL record bytes.
    BatchSize(u64),
    /// Flush batches to the OS and let it schedule writeback.
    #[default]
    OsManaged,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub shards: usize,
    pub mode: Mode,
    pub flush_policy: FlushPolicy,
    pub queue_capacity: usize,
    /// Sum of key lengths and value backing capacities in queued + detached WAL events.
    pub queue_bytes: usize,
    pub snapshot_wal_bytes: u64,
    /// SnapshotOnly interval. Each dirty shard maintains its own timer.
    pub snapshot_interval: Duration,
    pub snapshot_chunk_slots: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            shards: 8,
            mode: Mode::default(),
            flush_policy: FlushPolicy::default(),
            queue_capacity: 4096,
            queue_bytes: 16 << 20,
            snapshot_wal_bytes: 64 << 20,
            snapshot_interval: Duration::from_secs(60),
            snapshot_chunk_slots: 64,
        }
    }
}

impl Config {
    fn validate(&self) -> io::Result<()> {
        if !self.shards.is_power_of_two() || self.shards > u32::MAX as usize {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "shard count must be a power of two",
            ));
        }
        if self.mode != Mode::Disabled && self.snapshot_chunk_slots == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "zero snapshot chunk size",
            ));
        }
        if self.mode == Mode::AsyncWalAndSnapshot
            && (self.queue_capacity == 0
                || self.queue_bytes == 0
                || self.snapshot_wal_bytes == 0
                || self.flush_policy == FlushPolicy::BatchSize(0))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "zero WAL queue, sync or snapshot threshold",
            ));
        }
        if self.mode == Mode::SnapshotOnly && self.snapshot_interval.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "zero snapshot interval",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteError {
    /// The operation was not applied. Retry is safe.
    Full,
    TooLarge,
    /// Inspect stats(id).error for the first background error.
    Failed,
    SequenceExhausted,
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Full => "shard WAL queue full",
            Self::TooLarge => "record exceeds the configured limit",
            Self::Failed => "shard persistence failed",
            Self::SequenceExhausted => "shard sequence exhausted",
        })
    }
}
impl std::error::Error for WriteError {}

#[derive(Clone, Debug, Default)]
pub struct ShardStats {
    pub sequence: u64,
    /// WAL suffix bytes discarded by this shard on this open.
    pub repaired_bytes: u64,
    pub full: u64,
    pub pending: usize,
    pub pending_bytes: usize,
    pub peak_pending: usize,
    pub peak_pending_bytes: usize,
    pub snapshots: u64,
    pub wal_records: u64,
    pub wal_syncs: u64,
    pub error: Option<String>,
}

struct Event {
    seq: u64,
    key: Arc<[u8]>,
    value: Option<Arc<Vec<u8>>>,
}

impl Event {
    fn charge(&self) -> usize {
        self.key.len() + self.value.as_ref().map_or(0, |v| v.capacity())
    }
}

struct Local<S> {
    table: S,
    producer: Option<rtrb::Producer<Event>>,
    checkpoint: Option<checkpoint::Request>,
    stats: ShardStats,
    flush_requested: u64,
    flush_done: u64,
    last_sync_request: u64,
    stopping: bool,
}

struct Shared<S> {
    local: Mutex<Local<S>>,
    wake: Condvar,
    flushed: Condvar,
    space: Condvar,
    snapshot_tick: AtomicU64,
}

struct Shard<S> {
    shared: Arc<Shared<S>>,
    worker: Option<JoinHandle<()>>,
}

impl<S: ShardState> Shard<S> {
    fn modify<const WAIT: bool>(
        &self,
        config: &Config,
        key_len: usize,
        value_len: usize,
        value_capacity: usize,
        build: impl FnOnce() -> (Arc<[u8]>, Option<Arc<Vec<u8>>>),
    ) -> Result<(), WriteError> {
        let shared = &self.shared;
        if config.mode != Mode::Disabled && key_len.saturating_add(value_len) > MAX_RECORD_BYTES {
            return Err(WriteError::TooLarge);
        }
        let charge = key_len.saturating_add(value_capacity);
        if config.mode == Mode::AsyncWalAndSnapshot && charge > config.queue_bytes {
            return Err(WriteError::TooLarge);
        }
        let mut local = shared.local.lock();
        loop {
            if local.stats.error.is_some() {
                return Err(WriteError::Failed);
            }
            if config.mode != Mode::AsyncWalAndSnapshot
                || (local.stats.pending < config.queue_capacity
                    && charge <= config.queue_bytes - local.stats.pending_bytes)
            {
                break;
            }
            if !WAIT {
                local.stats.full = local.stats.full.saturating_add(1);
                return Err(WriteError::Full);
            }
            shared.space.wait(&mut local);
        }
        let seq = local
            .stats
            .sequence
            .checked_add(1)
            .ok_or(WriteError::SequenceExhausted)?;
        let (key, value) = build();
        if config.mode == Mode::AsyncWalAndSnapshot {
            local.table.apply(key.clone(), value.clone());
            let producer = local.producer.as_mut().expect("WAL shard producer");
            let wake = producer.slots() == config.queue_capacity;
            producer
                .push(Event { seq, key, value })
                .unwrap_or_else(|_| unreachable!("pending budget reserves a ring slot"));
            let st = &mut local.stats;
            st.pending += 1;
            st.pending_bytes += charge;
            st.peak_pending = st.peak_pending.max(st.pending);
            st.peak_pending_bytes = st.peak_pending_bytes.max(st.pending_bytes);
            st.sequence = seq;
            drop(local);
            if wake {
                shared.wake.notify_one();
            }
        } else {
            local.table.apply(key, value);
            local.stats.sequence = seq;
        }
        Ok(())
    }

    fn open(path: &Path, config: &Config, id: usize) -> io::Result<Self> {
        let mut table = S::default();
        let disk = if config.mode == Mode::Disabled {
            None
        } else {
            let disk = Disk::open(
                &path.join(format!("shard_{id}")),
                id,
                config.shards,
                config.mode == Mode::AsyncWalAndSnapshot,
                |_, key, value| {
                    table.apply(Arc::from(key), value.map(|v| Arc::new(v.to_vec())));
                },
            )?;
            Some(disk)
        };
        let sequence = disk.as_ref().map_or(0, Disk::last_seq);
        let repaired_bytes = disk.as_ref().map_or(0, Disk::repaired_bytes);
        let (producer, consumer) = if config.mode == Mode::AsyncWalAndSnapshot {
            let (tx, rx) = rtrb::RingBuffer::new(config.queue_capacity);
            (Some(tx), Some(rx))
        } else {
            (None, None)
        };
        let shared = Arc::new(Shared {
            local: Mutex::new(Local {
                table,
                producer,
                checkpoint: None,
                stats: ShardStats {
                    sequence,
                    repaired_bytes,
                    ..ShardStats::default()
                },
                flush_requested: 0,
                flush_done: 0,
                last_sync_request: 0,
                stopping: false,
            }),
            wake: Condvar::new(),
            flushed: Condvar::new(),
            space: Condvar::new(),
            snapshot_tick: AtomicU64::new(0),
        });
        let worker = match disk {
            Some(mut disk) => {
                let shared = shared.clone();
                let cfg = config.clone();
                Some(
                    thread::Builder::new()
                        .name(format!("shard-io-{id}"))
                        .spawn(move || {
                            let result =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    worker::run(&shared, &mut disk, &cfg, consumer)
                                }));
                            match result {
                                Ok(Ok(())) => return,
                                Ok(Err(e)) => worker::fail(&shared, e.to_string()),
                                Err(_) => {
                                    worker::fail(&shared, "persistence worker panicked".into())
                                }
                            }
                            // Keep the directory exclusively owned while the failed
                            // instance still serves its admitted in-memory state.
                            let mut local = shared.local.lock();
                            while !local.stopping {
                                shared.wake.wait(&mut local);
                            }
                        })?,
                )
            }
            None => None,
        };
        Ok(Self { shared, worker })
    }
}

impl<S> Shard<S> {
    fn request_flush(&self, sync: bool) -> io::Result<()> {
        if self.worker.is_none() {
            return Ok(());
        }
        let shared = &self.shared;
        let mut local = shared.local.lock();
        local.flush_requested = local
            .flush_requested
            .checked_add(1)
            .ok_or_else(|| io::Error::other("flush ticket exhausted"))?;
        let ticket = local.flush_requested;
        if sync {
            local.last_sync_request = ticket;
        }
        shared.wake.notify_one();
        while local.flush_done < ticket && local.stats.error.is_none() {
            shared.flushed.wait(&mut local);
        }
        match &local.stats.error {
            Some(e) => Err(io::Error::other(e.clone())),
            None => Ok(()),
        }
    }

    fn join(&mut self) -> io::Result<()> {
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| io::Error::other("shard worker panicked"))?;
        }
        match &self.shared.local.lock().stats.error {
            Some(error) => Err(io::Error::other(error.clone())),
            None => Ok(()),
        }
    }

    fn signal_stop(&self) {
        if self.worker.is_some() {
            self.shared.local.lock().stopping = true;
            self.shared.wake.notify_one();
        }
    }
}
impl<S> Drop for Shard<S> {
    fn drop(&mut self) {
        self.signal_stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Reference byte engine. Use EngineWith::open_with_state to supply a different shard table.
pub type Engine = EngineWith<MemoryShard>;

/// Open a byte database with eight independent WAL and snapshot workers.
/// A successful mutation is visible in memory and admitted to its shard queue.
/// Use a dedicated directory on a trusted local filesystem.
pub fn open(path: impl AsRef<Path>) -> io::Result<Engine> {
    Engine::open(path, Config::default())
}

pub struct EngineWith<S: ShardState> {
    shards: Vec<Shard<S>>,
    config: Config,
    live_path: std::path::PathBuf,
}

impl Engine {
    pub fn open(path: impl AsRef<Path>, config: Config) -> io::Result<Self> {
        Self::open_with_state(path, config)
    }
}

impl<S: ShardState> EngineWith<S> {
    pub fn open_with_state(path: impl AsRef<Path>, config: Config) -> io::Result<Self> {
        config.validate()?;
        let path = path.as_ref();
        if config.mode != Mode::Disabled {
            validate_directory(path, config.shards, config.mode)?;
        }
        let load = |id| Shard::<S>::open(path, &config, id);
        let shards = if config.mode == Mode::Disabled {
            (0..config.shards)
                .map(load)
                .collect::<io::Result<Vec<_>>>()?
        } else {
            thread::scope(|scope| -> io::Result<Vec<_>> {
                let jobs = (0..config.shards)
                    .map(|id| {
                        thread::Builder::new()
                            .name(format!("shard-open-{id}"))
                            .spawn_scoped(scope, move || load(id))
                    })
                    .collect::<io::Result<Vec<_>>>()?;
                jobs.into_iter()
                    .map(|job| {
                        job.join()
                            .map_err(|_| io::Error::other("shard recovery panicked"))?
                    })
                    .collect()
            })?
        };
        let live_path = if config.mode == Mode::AsyncWalAndSnapshot {
            path.canonicalize()?
        } else {
            path.into()
        };
        Ok(Self {
            shards,
            config,
            live_path,
        })
    }

    /// Stable FNV-1a followed by a high/low fold. Placement is public;
    /// the in-shard hash table has its own randomized hash.
    pub fn shard_for(&self, key: &[u8]) -> usize {
        let mut h = 0xcbf29ce484222325u64;
        for byte in key {
            h = (h ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
        }
        ((h ^ (h >> 32)) as usize) & (self.shards.len() - 1)
    }

    /// The callback borrows from one shard under its lock. It must not re-enter this engine.
    pub fn read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        f(self.shards[self.shard_for(key)]
            .shared
            .local
            .lock()
            .table
            .get(key))
    }

    pub fn try_put(&self, key: Vec<u8>, value: Vec<u8>) -> Result<(), WriteError> {
        self.put_owned::<false>(key, value)
    }

    /// Wait for space in the selected shard, then publish and enqueue once.
    /// A stalled worker can block this call; use `try_put` to reject overload.
    /// The caller's input remains owned by this call until admission or error.
    pub fn put(&self, key: Vec<u8>, value: Vec<u8>) -> Result<(), WriteError> {
        self.put_owned::<true>(key, value)
    }

    fn put_owned<const WAIT: bool>(&self, key: Vec<u8>, value: Vec<u8>) -> Result<(), WriteError> {
        let id = self.shard_for(&key);
        self.shards[id].modify::<WAIT>(
            &self.config,
            key.len(),
            value.len(),
            value.capacity(),
            || (key.into(), Some(Arc::new(value))),
        )
    }

    pub fn try_put_shared(&self, key: &Arc<[u8]>, value: &Arc<Vec<u8>>) -> Result<(), WriteError> {
        self.shards[self.shard_for(key)].modify::<false>(
            &self.config,
            key.len(),
            value.len(),
            value.capacity(),
            || (key.clone(), Some(value.clone())),
        )
    }

    pub fn try_delete(&self, key: Vec<u8>) -> Result<(), WriteError> {
        self.shards[self.shard_for(&key)]
            .modify::<false>(&self.config, key.len(), 0, 0, || (key.into(), None))
    }

    /// Odd during a snapshot, even otherwise. A changed tick detects a whole snapshot
    /// between two observations. This diagnostic does not acquire a shard lock.
    pub fn snapshot_tick(&self, id: usize) -> u64 {
        self.shards[id].shared.snapshot_tick.load(Ordering::Acquire)
    }
    pub fn stats(&self, id: usize) -> ShardStats {
        self.shards[id].shared.local.lock().stats.clone()
    }

    /// Wait until the OS has the admitted prefix of one shard. With SnapshotOnly
    /// a dirty shard publishes an image. OS-managed mode forces no media sync.
    pub fn drain_shard(&self, id: usize) -> io::Result<()> {
        self.request_flush(id, false)
    }

    /// Drain one shard and synchronize its current WAL, or a new image when one
    /// is produced. A previously OS-managed image is not retroactively synced.
    pub fn flush_shard(&self, id: usize) -> io::Result<()> {
        self.request_flush(id, true)
    }

    fn request_flush(&self, id: usize, sync: bool) -> io::Result<()> {
        let shard = self
            .shards
            .get(id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "shard id"))?;
        shard.request_flush(sync)
    }

    /// Drain every shard independently on orderly shutdown and expose background failures.
    /// This is lifecycle management, with no shared cut across shards.
    pub fn close(mut self) -> io::Result<()> {
        for shard in &self.shards {
            shard.signal_stop();
        }
        let mut first = None;
        for shard in &mut self.shards {
            if let Err(error) = shard.join() {
                first.get_or_insert(error);
            }
        }
        first.map_or(Ok(()), Err)
    }
}

impl<S: ShardState> Drop for EngineWith<S> {
    fn drop(&mut self) {
        for shard in &self.shards {
            shard.signal_stop();
        }
    }
}

fn invalid_layout() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid shard layout or configuration mismatch",
    )
}

const STAGE_PREFIX: &str = ".stage-";

fn is_layout_stage(name: &str) -> bool {
    let Some(parts) = name.strip_prefix(".stage-layout-v2-") else {
        return false;
    };
    let Some((count, mode)) = parts.split_once('-') else {
        return false;
    };
    let Ok(n) = count.parse::<u32>() else {
        return false;
    };
    n.is_power_of_two() && count == n.to_string() && matches!(mode, "wal" | "snapshot")
}

// A failed legacy probe can leave .lock; closed or concurrently prepared layout
// stages never contain database files. Data directories without a published
// layout are ambiguous and must not acquire a guessed mode or shard count.
fn inspect_root(path: &Path, shards: usize, virgin: bool) -> io::Result<usize> {
    let mut found = 0;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let filename = entry.file_name();
        let name = filename.to_str().ok_or_else(invalid_layout)?;
        let stage = is_layout_stage(name);
        let kind = match entry.file_type() {
            Err(e) if stage && e.kind() == io::ErrorKind::NotFound => continue,
            result => result?,
        };
        if name == ".lock" && kind.is_file() {
            continue;
        }
        if !kind.is_dir() {
            return Err(invalid_layout());
        }
        if name == "state.wal" || stage {
            continue;
        }
        let id = name
            .strip_prefix("shard_")
            .and_then(|n| n.parse::<usize>().ok());
        if !id.is_some_and(|i| i < shards && name == format!("shard_{i}")) {
            return Err(invalid_layout());
        }
        if virgin && fs::read_dir(entry.path())?.next().transpose()?.is_some() {
            return Err(invalid_layout());
        }
        found += 1;
    }
    Ok(found)
}

fn layout_ready(marker: &Path, identity: &str) -> io::Result<bool> {
    if !fs::symlink_metadata(marker)?.is_dir() {
        return Err(invalid_layout());
    }
    let mut selected = false;
    let mut ready = false;
    for item in fs::read_dir(marker)? {
        let item = item?;
        if !item.file_type()?.is_dir() {
            return Err(invalid_layout());
        }
        let name = item.file_name();
        if name == identity {
            selected = true;
        } else if name == "ready" {
            ready = true;
        } else {
            return Err(invalid_layout());
        }
    }
    if !selected {
        return Err(invalid_layout());
    }
    Ok(ready)
}

fn validate_directory(path: &Path, shards: usize, mode: Mode) -> io::Result<()> {
    fs::create_dir_all(path)?;
    let marker = path.join("state.wal");
    let mode = match mode {
        Mode::AsyncWalAndSnapshot => "wal",
        Mode::SnapshotOnly => "snapshot",
        Mode::Disabled => unreachable!("disabled engines have no persistence directory"),
    };
    let identity = format!("layout-v2-{shards}-{mode}");
    if !marker.try_exists()? {
        // No shard worker is allowed to initialize until there is an immutable
        // shared configuration. If another opener wins during this scan, its
        // marker decides; recheck it rather than guessing from directory names.
        let scan = inspect_root(path, shards, true);
        if !marker.try_exists()? {
            scan?;
            let stage = path.join(format!("{STAGE_PREFIX}{identity}"));
            let install = || -> io::Result<()> {
                fs::create_dir_all(stage.join(&identity))?;
                if layout_ready(&stage, &identity)? {
                    return Err(invalid_layout());
                }
                // A nonempty directory cannot replace another nonempty
                // directory (or a regular legacy WAL). No lock is required.
                fs::rename(&stage, &marker)
            };
            if let Err(error) = install() {
                if !marker.try_exists()? {
                    return Err(error);
                }
                // Best effort only: a concurrent contender of the same shape
                // may already have removed or renamed this empty staging area.
                let _ = fs::remove_dir(stage.join(&identity));
                let _ = fs::remove_dir(stage);
            }
        }
    }
    let ready = layout_ready(&marker, &identity)?;
    let found = inspect_root(path, shards, false)?;
    if ready {
        if found != shards {
            return Err(invalid_layout());
        }
    } else {
        // Only matching callers can finish this idempotent step. The ready
        // marker separates a stopped first opener from later directory loss.
        for id in 0..shards {
            fs::create_dir_all(path.join(format!("shard_{id}")))?;
        }
        fs::create_dir_all(marker.join("ready"))?;
    }
    Ok(())
}
