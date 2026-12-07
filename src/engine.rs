use crate::{ByteStore, Store};
use parking_lot::Mutex;
use std::any::Any;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

mod private {
    pub trait Sealed<V: ?Sized> {}
    impl<K, V> Sealed<V> for K where super::Store<K, V>: Default + Send + Sync + 'static {}
    impl Sealed<[u8]> for [u8] {}
}

/// Maps an application's key and value types to a concrete in-memory collection.
/// Used by [`NazoState::open`]. Sized native values retain their Rust representation.
/// A pair of byte slices declares variable-length binary content. Only these
/// built-in mappings can register a collection.
///
/// ```compile_fail
/// use nazo_state::{ByteStore, CollectionKey};
/// struct UnhashableKey;
/// impl CollectionKey<u32> for UnhashableKey {
///     type Collection = ByteStore;
/// }
/// ```
pub trait CollectionKey<V: ?Sized>: private::Sealed<V> {
    /// Handle target shared by every declaration of this schema and name.
    type Collection: Default + Send + Sync + 'static;
}

impl<K, V> CollectionKey<V> for K
where
    Store<K, V>: Default + Send + Sync + 'static,
{
    type Collection = Store<K, V>;
}

impl CollectionKey<[u8]> for [u8] {
    type Collection = ByteStore;
}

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
/// let users = db.open::<u64, User>("users");
/// let sessions = db.open::<String, Session>("sessions");
/// let cache = db.open::<[u8], [u8]>("cache");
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

    /// Open a named in-memory collection by its key and value types. The
    /// returned handle accesses the collection directly. Reopening with the same
    /// schema shares the handle. An incompatible declaration panics.
    pub fn open<K: ?Sized + CollectionKey<V>, V: ?Sized>(&self, name: &str) -> Arc<K::Collection> {
        let mut collections = self.collections.lock();
        if let Some(existing) = collections.get(name) {
            return Arc::clone(existing)
                .downcast::<K::Collection>()
                .unwrap_or_else(|_| {
                    panic!("collection {name:?} already has a different type or storage contract")
                });
        }
        let collection = Arc::new(K::Collection::default());
        collections.insert(name.to_owned(), collection.clone());
        collection
    }

    /// Declare or reuse an owned Rust collection. Panics if this name was
    /// already declared with another type or storage contract.
    pub fn collection<K, V>(&self, name: &str) -> Arc<Store<K, V>>
    where
        K: Eq + Hash + Send + Sync + 'static,
        V: Send + Sync + 'static,
    {
        self.open::<K, V>(name)
    }

    /// Declare or reuse a binary collection. Panics on a conflicting declaration.
    pub fn bytes(&self, name: &str) -> Arc<ByteStore> {
        self.open::<[u8], [u8]>(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn owned_vectors_keep_their_original_allocation() {
        let db = NazoState::new();
        let native = db.open::<Vec<u8>, Vec<u8>>("buffers");
        let through_old_api: Arc<Store<Vec<u8>, Vec<u8>>> = db.collection("buffers");
        assert!(Arc::ptr_eq(&native, &through_old_api));

        let mut value = Vec::with_capacity(4096);
        value.push(7);
        let ptr = value.as_ptr();
        let capacity = value.capacity();
        native.insert(vec![1], value);
        native.read(&[1][..], |v| assert_eq!(v.unwrap().as_ptr(), ptr));
        let taken = through_old_api.remove(&[1][..]).unwrap();
        assert_eq!(taken.as_ptr(), ptr);
        assert_eq!(taken.capacity(), capacity);
    }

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
                            let shared = if key % 2 == 0 {
                                db.open::<u64, u64>("ids")
                            } else {
                                db.collection("ids")
                            };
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
        let cache = db.open::<[u8], [u8]>("cache");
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
