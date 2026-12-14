//! Cold, shard-local WATCH registrations. Callers validate a token while
//! holding the same shard write guards used to publish their transaction.
use super::{ByteStore, Table, clock};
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

use super::signals::Signals as Watches;
#[derive(Default)]
pub(super) struct Tracking {
    pub(super) signals: super::signals::SignalMap,
    observers: smallvec::SmallVec<[Weak<KeyObserver>; 1]>,
    watches: Option<Arc<Registry>>,
    #[cfg(feature = "search")]
    epoch: u64,
}

impl Watches {
    pub(super) fn has_listeners(&self) -> bool {
        let Some(tracking) = &self.0 else {
            return false;
        };
        #[cfg(feature = "search")]
        if tracking.epoch != 0 {
            return true;
        }
        !tracking.observers.is_empty()
            || tracking
                .watches
                .as_ref()
                .is_some_and(|registry| registry.nonempty.load(Ordering::Relaxed))
    }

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
                    wakes: smallvec::SmallVec::new(),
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

    #[inline]
    pub(super) fn observe(&mut self, observer: &Arc<KeyObserver>) {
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
    pub(super) fn touch(&mut self, key: &[u8]) {
        self.publish(key, KeyPublication::Write);
    }

    #[inline]
    pub(super) fn publish(&mut self, key: &[u8], kind: KeyPublication) {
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
        if tracking.epoch != 0 {
            tracking.epoch = tracking.epoch.wrapping_add(1).max(1);
        }
        if let Some(registry) = &tracking.watches
            && registry.nonempty.load(Ordering::Relaxed)
        {
            Self::invalidate(registry, key);
        }
        #[cfg(feature = "search")]
        let indexed = tracking.epoch != 0;
        #[cfg(not(feature = "search"))]
        let indexed = false;
        if !indexed
            && tracking.signals.is_empty()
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
        let deadline = self
            .locate(hash, key, clock::fixed(&now))
            .and_then(|(_, entry)| entry?.expires_at);
        self.signals.register(key, deadline)
    }
}

impl ByteStore {
    /// Subscribe to physical key publications, including same-value writes.
    /// Registration is cold and does not allocate per key or change the normal
    /// write path for stores without watches/search/observers.
    #[doc(hidden)]
    pub fn observe_keys(&self, observer: &Arc<KeyObserver>) {
        for shard in &self.shards {
            shard.table.write().signals.observe(observer);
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
mod tests {
    use super::*;

    #[test]
    fn signal_and_watch_retire_independently() {
        for signal_first in [false, true] {
            let db = ByteStore::new(1);
            let signal = db.change_signal(Arc::from(&b"s"[..]));
            let [watch] = db.watch_keys(&[b"w"]).unwrap().try_into().unwrap();
            if signal_first {
                db.forget_signal(b"s", &signal);
                assert!(watch.unchanged_at(Instant::now()));
                db.set(b"w", b"value");
            } else {
                db.set(b"w", b"value");
                assert!(!db.shards[0].table.read().signals.is_empty());
                db.set(b"s", b"value");
            }
            assert!(!watch.unchanged_at(Instant::now()));
            assert!(db.shards[0].table.read().signals.0.is_none());
        }
    }
    #[test]
    fn expired_observer_registration_releases_unused_tracking() {
        let mut watches = Watches::default();
        let observer: Arc<KeyObserver> = Arc::new(|_, _| {});
        watches.observe(&observer);
        assert!(watches.0.is_some());
        drop(observer);
        watches.touch(b"key");
        assert!(watches.0.is_none());
    }

    #[test]
    fn observer_retirement_preserves_live_watches() {
        let mut watches = Watches::default();
        let token = watches.register(b"watched", None).unwrap();
        let observer: Arc<KeyObserver> = Arc::new(|_, _| {});
        watches.observe(&observer);
        drop(observer);
        watches.touch(b"other");
        assert!(token.unchanged_at(Instant::now()));
        watches.touch(b"watched");
        assert!(!token.unchanged_at(Instant::now()));
        assert!(watches.0.is_none());
    }

    #[test]
    #[cfg(feature = "search")]
    fn observer_retirement_preserves_the_search_epoch() {
        let mut watches = Watches::default();
        watches.track_index();
        let epoch = watches.index_epoch();
        let observer: Arc<KeyObserver> = Arc::new(|_, _| {});
        watches.observe(&observer);
        drop(observer);
        watches.touch(b"indexed");
        assert!(watches.0.is_some());
        assert_ne!(watches.index_epoch(), epoch);
    }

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
    fn independent_readiness_listeners_share_a_generation() {
        let db = ByteStore::new(1);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let first_calls = calls.clone();
        let first: Arc<Wake> = Arc::new(move || {
            first_calls.fetch_add(1, Ordering::Relaxed);
        });
        let second_calls = calls.clone();
        let second: Arc<Wake> = Arc::new(move || {
            second_calls.fetch_add(10, Ordering::Relaxed);
        });
        let watches = db.watch_keys(&[b"readiness"]).unwrap();
        watches[0].wake_on_change(&first);
        watches[0].wake_on_change(&first);
        watches[0].wake_on_change(&second);
        db.set(b"readiness", b"value");
        assert_eq!(calls.load(Ordering::Relaxed), 11);
        db.set(b"readiness", b"next value");
        assert_eq!(calls.load(Ordering::Relaxed), 11);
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
