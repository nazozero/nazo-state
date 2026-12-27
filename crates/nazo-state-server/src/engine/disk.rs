//! Standalone disk and tiered services use the ordinary RESP command engine.
//! Each changed batch is already synced when its store call returns.
use super::{Engine, LiveRowVisitor, string_bulk};
use nazo_state::{
    AccessConfig, AccessMode, Change, DatabaseId, DiskStore, EntryRef, MemoryUsage,
    TransactionEdit, TypedBackend,
    native::{ArrayConfig, NativeBackend, StreamConfig},
};
use std::{
    io,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub(crate) struct Disk {
    store: Arc<DiskStore>,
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
        // A full rewrite must never run on a reactor or a foreground append.
        std::thread::Builder::new()
            .name("disk-maintenance".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(100));
                    let Some(store) = maintenance.upgrade() else {
                        break;
                    };
                    if let Err(e) = store.sweep() {
                        eprintln!("disk maintenance: {e}");
                        if store.durability_barrier().is_err() {
                            break;
                        }
                        // A failed temporary rewrite leaves the live root usable.
                        drop(store);
                        std::thread::sleep(Duration::from_secs(30));
                    }
                }
            })?;
        Ok(Self {
            store,
            array: RwLock::default(),
            stream: RwLock::default(),
            roaring: AtomicBool::new(false),
        })
    }
}

impl Engine for Disk {
    #[cfg(feature = "disk")]
    const DISK: bool = true;
    const ATOMIC_COMMANDS: bool = true;
    #[cfg(feature = "replication")]
    const REPLICATION: bool = false;
    const MAY_BLOCK: bool = true;
    const NEEDS_SYNC: bool = true;
    #[cfg(target_os = "linux")]
    const SYNC_EACH_WRITE: bool = true;

    fn native_durable(&self) -> bool {
        true
    }
    fn barrier(&self) -> io::Result<bool> {
        self.store.durability_barrier()?;
        Ok(true)
    }
    fn checkpoint(&self) -> io::Result<bool> {
        self.store.compact()?;
        Ok(true)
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
    fn command_scope<R>(
        &self,
        run: impl FnOnce(
            &dyn nazo_state::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        self.store.transaction_scope_with_publish(
            |read| Ok(super::scoped_edits(self.store.as_ref(), run(read)?)),
            crate::client::tracking::published,
        )
    }
    fn commit_observed<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>], u64) -> io::Result<(Vec<TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.store.transaction_observed_with_publish(
            keys,
            |entries, expired| {
                Ok(super::observed_edits(
                    self.store.as_ref(),
                    keys,
                    run(entries, expired)?,
                ))
            },
            crate::client::tracking::published,
        )
    }
    fn commit_commands<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.store
            .native_transaction_with_publish(keys, run, crate::client::tracking::published)
    }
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
        crate::commands::Adapter(self).native_expire_if(key, at, |entry| {
            Ok(string_bulk(out, entry.map(|row| row.value))
                && entry.is_some_and(|row| at.is_some() || row.expires_at.is_some()))
        })?;
        Ok(())
    }
    fn logical_key_count(&self) -> io::Result<usize> {
        self.store.logical_key_count()
    }
    fn visit_live_rows(&self, visit: &mut LiveRowVisitor<'_>) -> io::Result<()> {
        self.store.visit_live_rows(visit)
    }
    fn scan_keys(
        &self,
        _id: u64,
        cursor: u64,
        count: usize,
        visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        self.store.scan_keys(cursor, count, visit)
    }
    fn key_memory(&self, key: &[u8]) -> io::Result<Option<nazo_state::KeyMemory>> {
        self.store.key_memory(key)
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
