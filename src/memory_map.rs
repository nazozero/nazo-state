use crate::{ByteStore, Store};
use std::hash::{BuildHasher, Hash};

/// Common owned insertion, borrowed read and removal for in-memory stores.
/// Ordinary calls use the inherent methods. Use this trait for code shared by
/// both implementations. A read callback must not re-enter the same store.
pub trait MemoryMap<K, V> {
    type Query: ?Sized;
    type View: ?Sized;
    fn insert(&self, key: K, value: V) -> Option<V>;
    fn read<R>(&self, key: &Self::Query, f: impl FnOnce(Option<&Self::View>) -> R) -> R;
    fn remove(&self, key: &Self::Query) -> Option<V>;
}

impl<K: Eq + Hash, V, S: BuildHasher> MemoryMap<K, V> for Store<K, V, S> {
    type Query = K;
    type View = V;
    fn insert(&self, key: K, value: V) -> Option<V> {
        Store::insert(self, key, value)
    }
    fn read<R>(&self, key: &K, f: impl FnOnce(Option<&V>) -> R) -> R {
        Store::read(self, key, f)
    }
    fn remove(&self, key: &K) -> Option<V> {
        Store::remove(self, key)
    }
}

impl MemoryMap<Vec<u8>, Vec<u8>> for ByteStore {
    type Query = [u8];
    type View = [u8];
    fn insert(&self, key: Vec<u8>, value: Vec<u8>) -> Option<Vec<u8>> {
        ByteStore::insert(self, &key, &value)
    }
    fn read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        ByteStore::read(self, key, f)
    }
    fn remove(&self, key: &[u8]) -> Option<Vec<u8>> {
        ByteStore::remove(self, key)
    }
}
