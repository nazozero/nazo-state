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

const MAX_KEYS_PER_SHARD: usize = 1024;
const MAX_KEY_BYTES: usize = 4105;

type Tokens = BTreeMap<Arc<[u8]>, Weak<AtomicBool>>;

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
        !self.changed.as_ref().unwrap().load(Ordering::Relaxed)
            && self.deadline.is_none_or(|at| at > now)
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
                .is_some_and(|w| w.as_ptr() == Arc::as_ptr(&changed))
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
pub(super) struct Watches(Option<Arc<Registry>>);

impl Watches {
    #[cold]
    fn register(&mut self, key: &[u8], deadline: Option<Instant>) -> io::Result<KeyWatch> {
        let registry = self.0.get_or_insert_with(Arc::default);
        let mut tokens = registry.tokens.lock();
        let (key, changed) = if let Some((owned, changed)) = tokens.get_key_value(key)
            && let Some(changed) = changed.upgrade()
        {
            (owned.clone(), changed)
        } else {
            if tokens.len() >= MAX_KEYS_PER_SHARD {
                return Err(io::Error::other("watch registration limit exceeded"));
            }
            let key: Arc<[u8]> = key.into();
            let changed = Arc::new(AtomicBool::new(false));
            tokens.insert(key.clone(), Arc::downgrade(&changed));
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

    #[inline]
    pub(super) fn touch(&mut self, key: &[u8]) {
        if let Some(registry) = &self.0
            && registry.nonempty.load(Ordering::Relaxed)
        {
            Self::invalidate(registry, key);
        }
    }

    #[cold]
    fn invalidate(registry: &Registry, key: &[u8]) {
        let mut tokens = registry.tokens.lock();
        if let Some(changed) = tokens.remove(key).and_then(|weak| weak.upgrade()) {
            changed.store(true, Ordering::Relaxed);
            registry
                .nonempty
                .store(!tokens.is_empty(), Ordering::Relaxed);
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
        if keys.len() > crate::MAX_WRITE_KEYS || keys.iter().any(|k| k.len() > MAX_KEY_BYTES) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "watch key limit exceeded",
            ));
        }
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
