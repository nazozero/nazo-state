//! Sequential SwissTable ablations. These are controls, not a new storage engine.
//!
//! `Cached` keeps its physical layout identical for all compile-time choices.
//! `REUSE` selects only the resident rehash callback. `FILTER` selects only the
//! full-hash prefilter before exact equality. Every variant stores the hash.
#![forbid(unsafe_code)]

use hashbrown::{HashMap, HashTable, hash_table::Entry};
use std::hash::{BuildHasher, Hash};
use std::mem::{replace, size_of};

/// Same sequential owned-value contract for the complete-table controls.
///
/// Allocation size is the table's requested allocation, excluding heap storage
/// owned by keys/values and allocator metadata. Capacity is the current logical
/// insertion capacity reported by hashbrown, not the physical bucket count.
pub trait Dictionary<K: Eq + Hash, V, S: BuildHasher>: Sized {
    fn new(capacity: usize, hasher: S) -> Self;
    fn read<R>(&self, key: &K, read: impl FnOnce(Option<&V>) -> R) -> R;
    fn insert(&mut self, key: K, value: V) -> Option<V>;
    fn remove(&mut self, key: &K) -> Option<V>;
    fn reserve(&mut self, additional: usize);
    fn shrink_to_fit(&mut self);
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn capacity(&self) -> usize;
    fn allocation_size(&self) -> usize;
    fn record_size() -> usize;
}

/// Direct mature HashMap: no explicit full-hash field.
pub struct Direct<K, V, S>(HashMap<K, V, S>);

impl<K: Eq + Hash, V, S: BuildHasher> Dictionary<K, V, S> for Direct<K, V, S> {
    fn new(capacity: usize, hasher: S) -> Self {
        Self(HashMap::with_capacity_and_hasher(capacity, hasher))
    }

    #[inline]
    fn read<R>(&self, key: &K, read: impl FnOnce(Option<&V>) -> R) -> R {
        read(self.0.get(key))
    }

    #[inline]
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        self.0.insert(key, value)
    }

    #[inline]
    fn remove(&mut self, key: &K) -> Option<V> {
        self.0.remove(key)
    }

    fn reserve(&mut self, additional: usize) {
        self.0.reserve(additional);
    }

    fn shrink_to_fit(&mut self) {
        self.0.shrink_to_fit();
    }

    fn len(&self) -> usize {
        self.0.len()
    }

    fn capacity(&self) -> usize {
        self.0.capacity()
    }

    fn allocation_size(&self) -> usize {
        self.0.allocation_size()
    }

    fn record_size() -> usize {
        size_of::<(K, V)>()
    }
}

#[repr(C)]
struct LeanRecord<K, V> {
    key: K,
    value: V,
}

/// Same HashTable API as Cached, with the resident hash field removed.
pub struct Lean<K, V, S> {
    table: HashTable<LeanRecord<K, V>>,
    hasher: S,
}

impl<K: Eq + Hash, V, S: BuildHasher> Dictionary<K, V, S> for Lean<K, V, S> {
    fn new(capacity: usize, hasher: S) -> Self {
        Self {
            table: HashTable::with_capacity(capacity),
            hasher,
        }
    }

    #[inline]
    fn read<R>(&self, key: &K, read: impl FnOnce(Option<&V>) -> R) -> R {
        let hash = self.hasher.hash_one(key);
        read(self.table.find(hash, |e| e.key == *key).map(|e| &e.value))
    }

    #[inline]
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        let hash = self.hasher.hash_one(&key);
        let hasher = &self.hasher;
        match self
            .table
            .entry(hash, |e| e.key == key, |e| hasher.hash_one(&e.key))
        {
            Entry::Occupied(mut entry) => Some(replace(&mut entry.get_mut().value, value)),
            Entry::Vacant(entry) => {
                entry.insert(LeanRecord { key, value });
                None
            }
        }
    }

    #[inline]
    fn remove(&mut self, key: &K) -> Option<V> {
        let hash = self.hasher.hash_one(key);
        self.table
            .find_entry(hash, |e| e.key == *key)
            .ok()
            .map(|entry| entry.remove().0.value)
    }

    fn reserve(&mut self, additional: usize) {
        let hasher = &self.hasher;
        self.table.reserve(additional, |e| hasher.hash_one(&e.key));
    }

    fn shrink_to_fit(&mut self) {
        let hasher = &self.hasher;
        self.table.shrink_to_fit(|e| hasher.hash_one(&e.key));
    }

    fn len(&self) -> usize {
        self.table.len()
    }

    fn capacity(&self) -> usize {
        self.table.capacity()
    }

    fn allocation_size(&self) -> usize {
        self.table.allocation_size()
    }

    fn record_size() -> usize {
        size_of::<LeanRecord<K, V>>()
    }
}

#[repr(C)]
struct CachedRecord<K, V> {
    hash: u64,
    key: K,
    value: V,
}

/// The same layout, hash storage, and HashTable API for both ablations.
pub struct Cached<K, V, S, const REUSE: bool, const FILTER: bool> {
    table: HashTable<CachedRecord<K, V>>,
    hasher: S,
}

impl<K: Eq + Hash, V, S: BuildHasher, const REUSE: bool, const FILTER: bool> Dictionary<K, V, S>
    for Cached<K, V, S, REUSE, FILTER>
{
    fn new(capacity: usize, hasher: S) -> Self {
        Self {
            table: HashTable::with_capacity(capacity),
            hasher,
        }
    }

    #[inline]
    fn read<R>(&self, key: &K, read: impl FnOnce(Option<&V>) -> R) -> R {
        let hash = self.hasher.hash_one(key);
        read(
            self.table
                .find(hash, |e| (!FILTER || e.hash == hash) && e.key == *key)
                .map(|e| &e.value),
        )
    }

    #[inline]
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        let hash = self.hasher.hash_one(&key);
        let hasher = &self.hasher;
        match self.table.entry(
            hash,
            |e| (!FILTER || e.hash == hash) && e.key == key,
            |e| {
                if REUSE {
                    e.hash
                } else {
                    hasher.hash_one(&e.key)
                }
            },
        ) {
            Entry::Occupied(mut entry) => Some(replace(&mut entry.get_mut().value, value)),
            Entry::Vacant(entry) => {
                entry.insert(CachedRecord { hash, key, value });
                None
            }
        }
    }

    #[inline]
    fn remove(&mut self, key: &K) -> Option<V> {
        let hash = self.hasher.hash_one(key);
        self.table
            .find_entry(hash, |e| (!FILTER || e.hash == hash) && e.key == *key)
            .ok()
            .map(|entry| entry.remove().0.value)
    }

    fn reserve(&mut self, additional: usize) {
        let hasher = &self.hasher;
        self.table.reserve(additional, |e| {
            if REUSE {
                e.hash
            } else {
                hasher.hash_one(&e.key)
            }
        });
    }

    fn shrink_to_fit(&mut self) {
        let hasher = &self.hasher;
        self.table.shrink_to_fit(|e| {
            if REUSE {
                e.hash
            } else {
                hasher.hash_one(&e.key)
            }
        });
    }

    fn len(&self) -> usize {
        self.table.len()
    }

    fn capacity(&self) -> usize {
        self.table.capacity()
    }

    fn allocation_size(&self) -> usize {
        self.table.allocation_size()
    }

    fn record_size() -> usize {
        size_of::<CachedRecord<K, V>>()
    }
}

/// Only insertion differs from `Cached<..., true, FILTER>`. It reserves/grows
/// only for an absent insertion.
pub struct LazyCached<K, V, S, const FILTER: bool = false>(Cached<K, V, S, true, FILTER>);

impl<K: Eq + Hash, V, S: BuildHasher, const FILTER: bool> Dictionary<K, V, S>
    for LazyCached<K, V, S, FILTER>
{
    fn new(capacity: usize, hasher: S) -> Self {
        Self(Cached::new(capacity, hasher))
    }

    #[inline]
    fn read<R>(&self, key: &K, read: impl FnOnce(Option<&V>) -> R) -> R {
        self.0.read(key, read)
    }

    #[inline]
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        let hash = self.0.hasher.hash_one(&key);
        if let Some(index) = self
            .0
            .table
            .find_bucket_index(hash, |e| (!FILTER || e.hash == hash) && e.key == key)
        {
            Some(replace(
                &mut self.0.table.get_bucket_mut(index).unwrap().value,
                value,
            ))
        } else {
            self.0
                .table
                .insert_unique(hash, CachedRecord { hash, key, value }, |e| e.hash);
            None
        }
    }

    #[inline]
    fn remove(&mut self, key: &K) -> Option<V> {
        self.0.remove(key)
    }

    fn reserve(&mut self, additional: usize) {
        self.0.reserve(additional);
    }

    fn shrink_to_fit(&mut self) {
        self.0.shrink_to_fit();
    }

    fn len(&self) -> usize {
        self.0.len()
    }

    fn capacity(&self) -> usize {
        self.0.capacity()
    }

    fn allocation_size(&self) -> usize {
        self.0.allocation_size()
    }

    fn record_size() -> usize {
        Cached::<K, V, S, true, FILTER>::record_size()
    }
}

#[cfg(test)]
mod tests;
