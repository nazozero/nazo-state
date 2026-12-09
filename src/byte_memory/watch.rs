//! Cold, shard-local WATCH registrations. Callers validate a token while
//! holding the same shard write guards used to publish their transaction.
use super::{ByteStore, Table};
use std::{
    collections::BTreeMap,
    io,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

type Wake = dyn Fn() + Send + Sync;
type Tokens = BTreeMap<Arc<[u8]>, Registration>;

#[derive(Debug)]
struct Registration {
    changed: Weak<AtomicBool>,
    wake: Option<Weak<Wake>>,
}

#[derive(Debug, Default)]
struct Registry {
    nonempty: AtomicBool,
    tokens: parking_lot::Mutex<Tokens>,
}

#[derive(Debug)]
pub struct KeyWatch {
    changed: Option<Arc<AtomicBool>>,
    deadline: Option<Instant>,
    registry: Weak<Registry>,
    key: Arc<[u8]>,
}

impl KeyWatch {
    /// Must be called with this key's write guard held for an atomic decision.
    pub fn unchanged_at(&self, now: Instant) -> bool {
        !self.changed.as_ref().unwrap().load(Ordering::Acquire)
            && self.deadline.is_none_or(|at| at > now)
    }

    #[doc(hidden)]
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Attach the one shared readiness pulse for this key generation. It may
    /// acquire a notifier lock but must never call back into the store.
    #[doc(hidden)]
    pub fn wake_on_change(&self, signal: &Arc<Wake>) {
        let generation = self.changed.as_ref().unwrap();
        if let Some(registry) = self.registry.upgrade() {
            let mut tokens = registry.tokens.lock();
            if let Some(entry) = tokens.get_mut(self.key.as_ref())
                && entry.changed.as_ptr() == Arc::as_ptr(generation)
            {
                entry.wake = Some(Arc::downgrade(signal));
                return;
            }
        }
        // A concurrent publication retired the generation before attachment.
        signal();
    }
}

impl Drop for KeyWatch {
    fn drop(&mut self) {
        let Some(registry) = self.registry.upgrade() else {
            return;
        };
        let mut tokens = registry.tokens.lock();
        // Drop our generation under the registry lock. Removing it at the
        // last handle retires the key even if no thread ever writes it.
        let changed = self.changed.take().unwrap();
        if Arc::strong_count(&changed) == 1
            && tokens
                .get(self.key.as_ref())
                .is_some_and(|entry| entry.changed.as_ptr() == Arc::as_ptr(&changed))
        {
            tokens.remove(self.key.as_ref());
            registry
                .nonempty
                .store(!tokens.is_empty(), Ordering::Relaxed);
        }
        // The next drop must see our refcount change under the same mutex.
        drop(changed);
    }
}

#[derive(Default)]
pub(super) struct Watches(Option<Box<Tracking>>);
#[derive(Default)]
struct Tracking {
    watches: Option<Arc<Registry>>,
    #[cfg(feature = "search")]
    epoch: u64,
    #[cfg(feature = "search")]
    orders: Option<Orders>,
}

#[cfg(feature = "search")]
#[derive(Default)]
struct Orders {
    rows: hashbrown::HashMap<Vec<u8>, u64, ahash::RandomState>,
    failed: bool,
}
#[cfg(feature = "search")]
impl Orders {
    fn reserve(&mut self, key: &[u8]) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::new(
                io::ErrorKind::OutOfMemory,
                "ERR search mutation order allocation failed",
            ));
        }
        if self.rows.contains_key(key) {
            return Ok(());
        }
        self.rows
            .try_reserve(1)
            .map_err(|_| io::ErrorKind::OutOfMemory)?;
        let mut owned = Vec::new();
        owned
            .try_reserve_exact(key.len())
            .map_err(|_| io::ErrorKind::OutOfMemory)?;
        owned.extend_from_slice(key);
        self.rows.insert(owned, 0);
        Ok(())
    }
    fn next(&mut self, key: &[u8]) -> io::Result<u64> {
        self.reserve(key)?;
        INDEX_SEQUENCE
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| io::Error::other("ERR search mutation sequence exhausted"))
    }
}
// Only stores with an active Query Engine index use this clock. Shard guards
// serialize publication of each key, and the clock orders distinct shards.
#[cfg(feature = "search")]
static INDEX_SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Watches {
    #[cold]
    fn register(&mut self, key: &[u8], deadline: Option<Instant>) -> io::Result<KeyWatch> {
        let registry = self
            .0
            .get_or_insert_with(Default::default)
            .watches
            .get_or_insert_with(Arc::default);
        let mut tokens = registry.tokens.lock();
        let (key, changed) = if let Some((owned, changed)) = tokens.get_key_value(key)
            && let Some(changed) = changed.changed.upgrade()
        {
            (owned.clone(), changed)
        } else {
            let key: Arc<[u8]> = key.into();
            let changed = Arc::new(AtomicBool::new(false));
            tokens.insert(
                key.clone(),
                Registration {
                    changed: Arc::downgrade(&changed),
                    wake: None,
                },
            );
            registry.nonempty.store(true, Ordering::Relaxed);
            (key, changed)
        };
        Ok(KeyWatch {
            changed: Some(changed),
            deadline,
            registry: Arc::downgrade(registry),
            key,
        })
    }

    #[cfg(feature = "search")]
    pub(super) fn index_epoch(&self) -> u64 {
        self.0.as_ref().map_or(0, |x| x.epoch)
    }
    #[cfg(feature = "search")]
    pub(super) fn track_index(&mut self) {
        let t = self.0.get_or_insert_with(Default::default);
        t.epoch = t.epoch.max(1);
    }

    #[cfg(feature = "search")]
    pub(super) fn track_order(&mut self) {
        self.track_index();
        self.0
            .as_mut()
            .unwrap()
            .orders
            .get_or_insert_with(Default::default);
    }

    #[cfg(feature = "search")]
    pub(super) fn order_keys(&self) -> impl Iterator<Item = &[u8]> {
        self.0
            .iter()
            .flat_map(|t| t.orders.iter())
            .flat_map(|o| o.rows.keys())
            .map(Vec::as_slice)
    }
    #[cfg(feature = "search")]
    pub(super) fn order_count(&self) -> usize {
        self.0
            .as_ref()
            .and_then(|t| t.orders.as_ref())
            .map_or(0, |o| o.rows.len())
    }
    #[cfg(feature = "search")]
    pub(super) fn forget_index_key(&mut self, key: &[u8]) {
        if let Some(orders) = self.0.as_mut().and_then(|t| t.orders.as_mut()) {
            orders.rows.remove(key);
        }
    }

    #[cfg(feature = "search")]
    pub(super) fn index_sequence(&self, key: &[u8]) -> io::Result<u64> {
        let Some(orders) = self.0.as_ref().and_then(|t| t.orders.as_ref()) else {
            return Ok(0);
        };
        if orders.failed {
            return Err(io::Error::new(
                io::ErrorKind::OutOfMemory,
                "ERR search mutation order allocation failed",
            ));
        }
        Ok(orders.rows.get(key).copied().unwrap_or(0))
    }

    #[inline]
    pub(super) fn touch(&mut self, key: &[u8]) {
        let Some(tracking) = self.0.as_mut() else {
            return;
        };
        #[cfg(feature = "search")]
        if tracking.epoch != 0 {
            tracking.epoch = tracking.epoch.wrapping_add(1).max(1);
        }
        #[cfg(feature = "search")]
        if let Some(orders) = &mut tracking.orders {
            match orders.next(key) {
                Ok(sequence) => *orders.rows.get_mut(key).unwrap() = sequence,
                Err(_) => orders.failed = true,
            }
        }
        if let Some(registry) = &tracking.watches
            && registry.nonempty.load(Ordering::Relaxed)
        {
            Self::invalidate(registry, key);
        }
    }

    #[cold]
    fn invalidate(registry: &Registry, key: &[u8]) {
        let mut tokens = registry.tokens.lock();
        if let Some(entry) = tokens.remove(key) {
            if let Some(changed) = entry.changed.upgrade() {
                changed.store(true, Ordering::Release);
            }
            registry
                .nonempty
                .store(!tokens.is_empty(), Ordering::Relaxed);
            drop(tokens);
            if let Some(wake) = entry.wake.and_then(|w| w.upgrade()) {
                wake();
            }
        }
    }
}

impl Table {
    fn watch(&mut self, hash: u64, key: &[u8], now: Instant) -> io::Result<KeyWatch> {
        let deadline = self
            .locate(hash, key, || now)
            .and_then(|(_, entry)| entry?.expires_at);
        self.watches.register(key, deadline)
    }
}

impl ByteStore {
    #[doc(hidden)]
    pub fn watch_keys(&self, keys: &[&[u8]]) -> io::Result<Vec<KeyWatch>> {
        let routes: Vec<_> = keys.iter().map(|k| self.write_route(k)).collect();
        let mut order: Vec<_> = (0..keys.len()).collect();
        order.sort_unstable_by_key(|&i| routes[i].1);
        let mut locks = Vec::new();
        let mut positions = vec![0; keys.len()];
        for group in order.chunk_by(|&a, &b| routes[a].1 == routes[b].1) {
            let position = locks.len();
            locks.push(self.shards[routes[group[0]].1].table.write());
            for &i in group {
                positions[i] = position;
            }
        }
        let now = Instant::now();
        keys.iter()
            .enumerate()
            .map(|(i, key)| locks[positions[i]].watch(routes[i].0, key, now))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness_pulse_observes_late_attachment_and_is_one_shot() {
        use std::sync::atomic::AtomicUsize;
        let db = ByteStore::new(1);
        let n = Arc::new(AtomicUsize::new(0));
        let counter = n.clone();
        let pulse: Arc<Wake> = Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        });
        let [first] = db.watch_keys(&[b"k"]).unwrap().try_into().unwrap();
        db.set(b"k", b"published");
        first.wake_on_change(&pulse);
        assert_eq!(n.load(Ordering::Relaxed), 1);
        let [second] = db.watch_keys(&[b"k"]).unwrap().try_into().unwrap();
        second.wake_on_change(&pulse);
        drop(first);
        db.set(b"other", b"unrelated");
        assert_eq!(n.load(Ordering::Relaxed), 1);
        db.set(b"k", b"next");
        db.set(b"k", b"no longer watched");
        assert_eq!(n.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn watches_drop_keys_without_writes_and_do_not_confuse_generations() {
        let db = ByteStore::new(1);
        for i in 0..2048u32 {
            drop(db.watch_keys(&[&i.to_le_bytes()]).unwrap());
        }
        let [first] = db.watch_keys(&[b"k"]).unwrap().try_into().unwrap();
        let [second] = db.watch_keys(&[b"k"]).unwrap().try_into().unwrap();
        db.set(b"k", b"new");
        let [third] = db.watch_keys(&[b"k"]).unwrap().try_into().unwrap();
        assert!(!KeyWatch::unchanged_at(&first, Instant::now()));
        assert!(!KeyWatch::unchanged_at(&second, Instant::now()));
        drop((first, second));
        assert!(KeyWatch::unchanged_at(&third, Instant::now()));
        db.set(b"k", b"new");
        assert!(!KeyWatch::unchanged_at(&third, Instant::now()));
    }

    #[test]
    fn expiry_does_not_require_sweeping_the_original_row() {
        let db = ByteStore::new(1);
        let deadline = Instant::now() + std::time::Duration::from_secs(60);
        db.put(b"expiry", b"value", Some(deadline)).unwrap();
        let [watch] = db.watch_keys(&[b"expiry"]).unwrap().try_into().unwrap();
        assert!(KeyWatch::unchanged_at(&watch, Instant::now()));
        assert!(!KeyWatch::unchanged_at(&watch, deadline));
        assert_eq!(db.resident_len(), 1);
    }
}
