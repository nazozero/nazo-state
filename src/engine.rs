use crate::{ByteStore, Store};
use parking_lot::Mutex;
use std::any::Any;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

/// An in-memory engine with named collections. Obtain handles during application
/// initialization, then share them with workers. Collection operations do not
/// access the engine's name registry. Atomic operations are per collection.
///
/// ```
/// use nazo_state::NazoState;
/// struct User { name: String }
/// struct Session(u64);
///
/// let db = NazoState::new();
/// let users = db.collection::<u64, User>("users");
/// let sessions = db.collection::<String, Session>("sessions");
/// let cache = db.bytes("cache");
/// users.insert(7, User { name: "Ada".into() });
/// sessions.insert("browser".into(), Session(7));
/// cache.set(b"ready", b"yes");
/// assert!(users.read(&7, |u| u.is_some_and(|u| u.name == "Ada")));
/// assert_eq!(sessions.remove("browser").unwrap().0, 7);
/// ```
#[derive(Default)]
pub struct NazoState {
    collections: Mutex<HashMap<String, Arc<dyn Any + Send + Sync>>>,
}

impl NazoState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Declare or reuse an owned Rust collection. Panics if this name was
    /// already declared with another type or storage contract.
    pub fn collection<K, V>(&self, name: &str) -> Arc<Store<K, V>>
    where
        K: Eq + Hash + Send + Sync + 'static,
        V: Send + Sync + 'static,
    {
        self.named(name, Store::new)
    }

    /// Declare or reuse a binary collection. Panics on a conflicting declaration.
    pub fn bytes(&self, name: &str) -> Arc<ByteStore> {
        self.named(name, ByteStore::default)
    }

    fn named<T: Any + Send + Sync>(&self, name: &str, create: impl FnOnce() -> T) -> Arc<T> {
        let mut collections = self.collections.lock();
        if let Some(existing) = collections.get(name) {
            return Arc::clone(existing).downcast::<T>().unwrap_or_else(|_| {
                panic!("collection {name:?} already has a different type or storage contract")
            });
        }
        let collection = Arc::new(create());
        collections.insert(name.to_owned(), collection.clone());
        collection
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_open_observes_one_collection() {
        let db = NazoState::new();
        let gate = std::sync::Barrier::new(4);
        let handles = std::thread::scope(|s| {
            let threads: Vec<_> = (0..4u64)
                .map(|key| {
                    s.spawn({
                        let db = &db;
                        let gate = &gate;
                        move || {
                            gate.wait();
                            let shared = db.collection::<u64, u64>("ids");
                            shared.insert(key, key);
                            shared
                        }
                    })
                })
                .collect();
            threads
                .into_iter()
                .map(|h| h.join().unwrap())
                .collect::<Vec<_>>()
        });
        for (i, handle) in handles.iter().enumerate() {
            assert!(Arc::ptr_eq(handle, &handles[0]));
            assert_eq!(handle.read(&(i as u64), |v| v.copied()), Some(i as u64));
        }
        let cache = db.bytes("cache");
        cache.set(b"k", b"v");
        assert!(Arc::ptr_eq(&cache, &db.bytes("cache")));
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || db.collection::<Vec<u8>, Vec<u8>>("cache")
            ))
            .is_err()
        );
        assert!(db.bytes("other").get_owned(b"k").is_none());
        assert!(NazoState::new().bytes("cache").get_owned(b"k").is_none());
        drop(db);
        assert_eq!(cache.remove(b"k").unwrap(), b"v");
    }
}
