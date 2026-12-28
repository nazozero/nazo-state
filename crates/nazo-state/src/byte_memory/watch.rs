//! Cold, shard-local WATCH registrations. Callers validate a token while
//! holding the same shard write guards used to publish their transaction.
use super::{ByteStore, Table};
use crate::time::Instant;
use std::{
    collections::BTreeMap,
    io,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

#[cfg(feature = "search")]
use std::sync::atomic::AtomicU64;

type Wake = dyn Fn() + Send + Sync;

/// Distinguish a committed value/deadline write from an observer-only event.
/// Internal representation changes produce neither event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyPublication {
    Write,
    Invalidate,
}
/// Runs under a shard guard. It must not panic, block on the store, or re-enter
/// it. The publisher keeps only a weak reference; retain the Arc to subscribe.
pub type KeyObserver = dyn Fn(&[u8], KeyPublication) + Send + Sync;

type Tokens = BTreeMap<Arc<[u8]>, Registration>;

#[derive(Debug)]
struct Registration {
    changed: Weak<AtomicBool>,
    wakes: smallvec::SmallVec<[Weak<Wake>; 1]>,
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

    /// Attach a readiness pulse to this key generation. The same callback is
    /// stored once. Callbacks may acquire a notifier lock but must never call
    /// back into the store.
    #[doc(hidden)]
    pub fn wake_on_change(&self, signal: &Arc<Wake>) {
        let generation = self.changed.as_ref().unwrap();
        if let Some(registry) = self.registry.upgrade() {
            let mut tokens = registry.tokens.lock();
            if let Some(entry) = tokens.get_mut(self.key.as_ref())
                && entry.changed.as_ptr() == Arc::as_ptr(generation)
            {
                let signal = Arc::downgrade(signal);
                entry.wakes.retain(|wake| wake.strong_count() != 0);
                if !entry.wakes.iter().any(|wake| Weak::ptr_eq(wake, &signal)) {
                    entry.wakes.push(signal);
                }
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
pub(crate) struct Watches(Option<Box<Tracking>>);
#[derive(Default)]
struct Tracking {
    observers: smallvec::SmallVec<[Weak<KeyObserver>; 1]>,
    watches: Option<Arc<Registry>>,
    #[cfg(feature = "search")]
    epoch: Option<(Arc<[AtomicU64]>, usize)>,
}

impl Watches {
    pub(crate) fn has_listeners(&self) -> bool {
        let Some(tracking) = &self.0 else {
            return false;
        };
        #[cfg(feature = "search")]
        if tracking.epoch.is_some() {
            return true;
        }
        !tracking.observers.is_empty()
            || tracking
                .watches
                .as_ref()
                .is_some_and(|registry| registry.nonempty.load(Ordering::Relaxed))
    }

    #[cold]
    pub(crate) fn register(&mut self, key: &[u8], at: Option<Instant>) -> io::Result<KeyWatch> {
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
                    wakes: smallvec::SmallVec::new(),
                },
            );
            registry.nonempty.store(true, Ordering::Relaxed);
            (key, changed)
        };
        Ok(KeyWatch {
            changed: Some(changed),
            deadline: at,
            registry: Arc::downgrade(registry),
            key,
        })
    }

    #[cfg(feature = "search")]
    pub(crate) fn index_epoch(&self) -> u64 {
        self.0
            .as_ref()
            .and_then(|tracking| tracking.epoch.as_ref())
            .map_or(0, |(epochs, id)| epochs[*id].load(Ordering::Relaxed))
    }
    #[cfg(feature = "search")]
    pub(crate) fn track_index(&mut self, epochs: &Arc<[AtomicU64]>, id: usize) {
        let t = self.0.get_or_insert_with(Default::default);
        if t.epoch.is_none() {
            epochs[id].store(1, Ordering::Release);
            t.epoch = Some((epochs.clone(), id));
        }
    }

    #[inline]
    pub(crate) fn observe(&mut self, observer: &Arc<KeyObserver>) {
        let tracking = self.0.get_or_insert_with(Default::default);
        tracking.observers.retain(|old| old.strong_count() != 0);
        let observer = Arc::downgrade(observer);
        if !tracking
            .observers
            .iter()
            .any(|old| Weak::ptr_eq(old, &observer))
        {
            tracking.observers.push(observer);
        }
    }

    #[inline]
    pub(crate) fn touch(&mut self, key: &[u8]) {
        self.publish(key, KeyPublication::Write);
    }

    #[inline]
    pub(crate) fn publish(&mut self, key: &[u8], kind: KeyPublication) {
        let Some(tracking) = self.0.as_mut() else {
            return;
        };
        tracking.observers.retain(|observer| {
            if let Some(observer) = observer.upgrade() {
                observer(key, kind);
                true
            } else {
                false
            }
        });
        #[cfg(feature = "search")]
        if let Some((epochs, id)) = &tracking.epoch {
            // Single writer under the table guard. No global counter or RMW.
            let epoch = &epochs[*id];
            epoch.store(
                epoch.load(Ordering::Relaxed).wrapping_add(1).max(1),
                Ordering::Release,
            );
        }
        if let Some(registry) = &tracking.watches
            && registry.nonempty.load(Ordering::Relaxed)
        {
            Self::invalidate(registry, key);
        }
        #[cfg(feature = "search")]
        let indexed = tracking.epoch.is_some();
        #[cfg(not(feature = "search"))]
        let indexed = false;
        if !indexed
            && tracking.observers.is_empty()
            && tracking
                .watches
                .as_ref()
                .is_none_or(|registry| !registry.nonempty.load(Ordering::Relaxed))
        {
            self.0 = None;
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
            for wake in entry.wakes.into_iter().filter_map(|wake| wake.upgrade()) {
                wake();
            }
        }
    }
}

impl Table {
    fn watch(&mut self, hash: u64, key: &[u8], now: Instant) -> io::Result<KeyWatch> {
        let deadline = self.find(hash, key).and_then(|bucket| {
            let at = self.set_deadline_at(bucket)?;
            (at > now).then_some(at)
        });
        self.watches.register(key, deadline)
    }
}

impl ByteStore {
    /// Subscribe to physical key publications, including same-value writes.
    /// Registration is cold and does not allocate per key or change the normal
    /// write path for stores without watches/search/observers.
    #[doc(hidden)]
    pub fn observe_keys(&self, observer: &Arc<KeyObserver>) {
        for shard in &self.shards {
            shard.table.write().watches.observe(observer);
        }
    }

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
#[path = "../../tests/unit/byte_memory/watch.rs"]
mod tests;
