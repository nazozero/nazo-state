use super::invalid;
use std::{
    io,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering, fence},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamConfig {
    pub node_max_bytes: u64,
    pub node_max_entries: u64,
    pub idmp_duration: u64,
    pub idmp_max_size: usize,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            node_max_bytes: 4096,
            node_max_entries: 100,
            idmp_duration: 100,
            idmp_max_size: 100,
        }
    }
}

impl StreamConfig {
    /// Accepted producer deduplication window in seconds, inclusive.
    pub const IDMP_DURATION: std::ops::RangeInclusive<u64> = 1..=86_400;
    /// Accepted number of retained IDs per producer, inclusive.
    pub const IDMP_MAX_SIZE: std::ops::RangeInclusive<usize> = 1..=10_000;

    pub fn validate(self) -> io::Result<()> {
        if self.node_max_bytes > i64::MAX as u64 {
            return Err(invalid("stream-node-max-bytes is out of range"));
        }
        if self.node_max_entries > i64::MAX as u64 {
            return Err(invalid("stream-node-max-entries is out of range"));
        }
        if !Self::IDMP_DURATION.contains(&self.idmp_duration) {
            return Err(invalid("stream-idmp-duration must be between 1 and 86400"));
        }
        if !Self::IDMP_MAX_SIZE.contains(&self.idmp_max_size) {
            return Err(invalid("stream-idmp-maxsize must be between 1 and 10000"));
        }
        Ok(())
    }

    pub fn approximate_trim_limit(self) -> usize {
        match (self.node_max_entries as i64).wrapping_mul(100) {
            limit @ 1.. => limit.min(1_000_000) as usize,
            _ => 10_000,
        }
    }
}

/// Ordinary Stream defaults require a single unset check. CONFIG changes allocate
/// the settings once. A sequence counter gives readers one coherent snapshot
/// without taking the writer mutex on each append.
#[derive(Default)]
pub(crate) struct StreamSettings(OnceLock<Overrides>);

struct Overrides {
    revision: AtomicU64,
    node_bytes: AtomicU64,
    node_entries: AtomicU64,
    producer: AtomicU64,
    writer: Mutex<()>,
}

impl Default for Overrides {
    fn default() -> Self {
        let config = StreamConfig::default();
        Self {
            revision: AtomicU64::new(0),
            node_bytes: AtomicU64::new(config.node_max_bytes),
            node_entries: AtomicU64::new(config.node_max_entries),
            producer: AtomicU64::new(config.idmp_duration | (config.idmp_max_size as u64) << 32),
            writer: Mutex::new(()),
        }
    }
}

impl StreamSettings {
    fn get(&self) -> StreamConfig {
        let Some(settings) = self.0.get() else {
            return StreamConfig::default();
        };
        loop {
            let revision = settings.revision.load(Ordering::Acquire);
            if revision & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let node_max_bytes = settings.node_bytes.load(Ordering::Relaxed);
            let node_max_entries = settings.node_entries.load(Ordering::Relaxed);
            let producer = settings.producer.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            if settings.revision.load(Ordering::Relaxed) == revision {
                return StreamConfig {
                    node_max_bytes,
                    node_max_entries,
                    idmp_duration: producer & u32::MAX as u64,
                    idmp_max_size: (producer >> 32) as usize,
                };
            }
        }
    }

    fn set(&self, config: StreamConfig) -> io::Result<()> {
        config.validate()?;
        if self.0.get().is_none() && config == StreamConfig::default() {
            return Ok(());
        }
        let settings = self.0.get_or_init(Overrides::default);
        let _writer = settings
            .writer
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        settings.revision.fetch_add(1, Ordering::AcqRel);
        settings
            .node_bytes
            .store(config.node_max_bytes, Ordering::Relaxed);
        settings
            .node_entries
            .store(config.node_max_entries, Ordering::Relaxed);
        settings.producer.store(
            config.idmp_duration | (config.idmp_max_size as u64) << 32,
            Ordering::Relaxed,
        );
        settings.revision.fetch_add(1, Ordering::Release);
        Ok(())
    }
}

impl crate::ByteStore {
    pub fn stream_config(&self) -> StreamConfig {
        self.stream_settings.get()
    }

    pub fn set_stream_config(&self, config: StreamConfig) -> io::Result<()> {
        self.stream_settings.set(config)
    }
}
