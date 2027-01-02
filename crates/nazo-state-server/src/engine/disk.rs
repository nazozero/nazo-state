//! Standalone disk and tiered services use the ordinary RESP command engine.
//! Each changed batch is already synced when its store call returns.
use super::{Engine, LiveRowVisitor, getex_change};
use nazo_state::{
    AccessConfig, AccessMode, Change, DatabaseId, DiskStore, EntryRef, MemoryUsage, TypedBackend,
    native::{ArrayConfig, NativeBackend, StreamConfig},
};
use std::{
    io,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, TrySendError},
    },
    time::{Duration, Instant},
};

type Checkpoint = Box<dyn FnOnce(io::Result<()>) + Send>;

pub(crate) struct Disk {
    store: Arc<DiskStore>,
    checkpoint: mpsc::SyncSender<Checkpoint>,
    array: RwLock<ArrayConfig>,
    stream: RwLock<StreamConfig>,
    roaring: AtomicBool,
}

impl Disk {
    pub(crate) fn new(store: DiskStore) -> io::Result<Self> {
        if store.native_opaque_search_catalog() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "standalone disk service cannot maintain embedded Search indexes",
            ));
        }
        let store = Arc::new(store);
        let maintenance = Arc::downgrade(&store);
        let (checkpoint, requests) = mpsc::sync_channel::<Checkpoint>(1);
        // A full rewrite must never run on a reactor or a foreground append.
        std::thread::Builder::new()
            .name("disk-maintenance".into())
            .spawn(move || {
                const PERIOD: Duration = Duration::from_millis(100);
                let mut sweep_at = Instant::now() + PERIOD;
                loop {
                    let request =
                        requests.recv_timeout(sweep_at.saturating_duration_since(Instant::now()));
                    let Some(store) = maintenance.upgrade() else {
                        break;
                    };
                    match request {
                        Ok(complete) => {
                            complete(store.compact());
                            if Instant::now() < sweep_at {
                                continue;
                            }
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    let interval = if let Err(e) = store.sweep() {
                        eprintln!("disk maintenance: {e}");
                        // Back off automatic retries but keep serving control requests.
                        Duration::from_secs(30)
                    } else {
                        PERIOD
                    };
                    sweep_at = Instant::now() + interval;
                }
            })?;
        Ok(Self {
            store,
            checkpoint,
            array: RwLock::default(),
            stream: RwLock::default(),
            roaring: AtomicBool::new(false),
        })
    }
}

impl Engine for Disk {
    const DISK: bool = true;
    #[cfg(feature = "replication")]
    const REPLICATION: bool = false;
    const MAY_BLOCK: bool = true;
    const NEEDS_SYNC: bool = true;

    fn set_active_expiry(&self, enabled: bool) {
        self.store.native_set_active_expiry(enabled);
    }
    fn set_expiry_pause(&self, until: u64) {
        self.store.native_set_expiry_pause(until);
    }
    fn lazy_expiry_enabled(&self) -> bool {
        self.store.native_lazy_expiry_enabled()
    }
    fn native_durable(&self) -> bool {
        true
    }
    fn barrier(&self) -> io::Result<bool> {
        self.store.durability_barrier()?;
        Ok(true)
    }
    fn submit_checkpoint(&self, complete: Checkpoint) -> io::Result<()> {
        self.checkpoint.try_send(complete).map_err(|err| match err {
            TrySendError::Full(_) => io::ErrorKind::WouldBlock.into(),
            TrySendError::Disconnected(_) => io::ErrorKind::BrokenPipe.into(),
        })
    }
    fn sweep(&self) -> io::Result<()> {
        // Expiry and log reclamation run together on the maintenance thread.
        Ok(())
    }

    fn get<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.store.native_read(key, read)
    }
    fn entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.store.native_entry(key, read)
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.store.native_read_many(keys, read)
    }
    fn contains_key(&self, key: &[u8]) -> io::Result<bool> {
        self.store.contains_bytes(key)
    }
    fn count_existing(&self, keys: &[&[u8]]) -> io::Result<usize> {
        self.store.count_existing(keys)
    }
    fn put(&self, key: &[u8], value: &[u8], deadline: Option<Instant>) -> io::Result<()> {
        self.store.put(key, value, deadline)
    }
    fn put_many_borrowed_prefix(&self, entries: &[(&[u8], &[u8])]) -> io::Result<usize> {
        // The plain SET pipeline excludes escaped values and nonzero databases.
        // Binary keys starting with FF still need the DB0 namespace prefix.
        DatabaseId(0).with_pairs(entries, |pairs| self.replace_many(pairs))?;
        Ok(entries.len())
    }
    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        self.store.native_put_many(entries)
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        self.store.delete_bytes(key)
    }
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        self.store.remove_many_borrowed(keys.collect())
    }
    fn update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.store.native_update(key, edit)
    }
    fn observe_keys(&self, observer: &std::sync::Arc<nazo_state::KeyObserver>) -> io::Result<()> {
        self.store.observe_keys(observer)
    }
    fn watch_keys(&self, keys: &[&[u8]]) -> io::Result<Vec<nazo_state::KeyWatch>> {
        self.store.watch_keys(keys)
    }
    super::store_transactions!(self => self.store.as_ref());

    fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        self.store.expiration(key)
    }
    fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.store.native_ttl(key)
    }
    fn expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.store.native_expire(key, at)
    }
    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        self.store.expire_if(key, at, accept)
    }
    fn getex(&self, key: &[u8], at: Option<Instant>, out: &mut Vec<u8>) -> io::Result<()> {
        // Use the command adapter's expiration edit to avoid rewriting the value.
        crate::commands::Adapter(self)
            .native_expire_if(key, at, |entry| Ok(getex_change(out, entry, at)))?;
        Ok(())
    }
    fn visit_live_keys(&self, visit: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
        self.store.visit_live_keys(visit)
    }
    fn visit_live_rows(&self, visit: &mut LiveRowVisitor<'_>) -> io::Result<()> {
        self.store.visit_live_rows(visit)
    }
    fn scan_keys(
        &self,
        _with_values: bool,
        cursor: u64,
        count: usize,
        visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        self.store.scan_key_types(cursor, count, visit)
    }
    fn key_memory(&self, key: &[u8]) -> io::Result<Option<nazo_state::KeyMemory>> {
        self.store.key_memory(key)
    }
    fn indexed_type(&self, key: &[u8]) -> io::Result<Option<(&'static str, usize)>> {
        self.store.type_and_length(key)
    }
    fn memory_usage(&self) -> io::Result<MemoryUsage> {
        self.store.memory_usage()
    }
    fn reclaim_memory(&self) -> io::Result<()> {
        self.store.purge_cache()
    }
    fn configure_access(&self, config: AccessConfig) -> io::Result<()> {
        // The service initializes its default no-eviction policy in LRU mode.
        // Disk cache replacement is independent of per-key eviction metadata.
        match config.mode {
            AccessMode::Disabled | AccessMode::Lru => Ok(()),
            _ => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "disk access tracking",
            )),
        }
    }
    fn array_config(&self) -> ArrayConfig {
        *self.array.read().unwrap()
    }
    fn set_array_config(&self, config: ArrayConfig) -> io::Result<()> {
        config.validate()?;
        *self.array.write().unwrap() = config;
        Ok(())
    }
    fn stream_config(&self) -> StreamConfig {
        *self.stream.read().unwrap()
    }
    fn set_stream_config(&self, config: StreamConfig) -> io::Result<()> {
        config.validate()?;
        *self.stream.write().unwrap() = config;
        Ok(())
    }
    fn bitmap_default_roaring(&self) -> bool {
        self.roaring.load(Ordering::Relaxed)
    }
    fn set_bitmap_default_roaring(&self, enabled: bool) -> io::Result<()> {
        self.roaring.store(enabled, Ordering::Relaxed);
        Ok(())
    }
}
