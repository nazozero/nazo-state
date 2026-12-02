use super::{Record, Store, Table};
use parking_lot::RwLockWriteGuard;
use std::fmt;
use std::hash::{BuildHasher, Hash};
use std::time::Instant;

/// Maximum number of submitted positions in an owned batch, including repeats.
pub const MAX_WRITE_KEYS: usize = 64;

/// An owned replacement or removal exceeded [`MAX_WRITE_KEYS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooManyWriteKeys;
impl fmt::Display for TooManyWriteKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "atomic batch accepts at most {MAX_WRITE_KEYS} positions")
    }
}
impl std::error::Error for TooManyWriteKeys {}

#[derive(Default, Clone, Copy)]
struct Route {
    hash: u64,
    guard: usize,
    bucket: Option<usize>,
}

#[derive(Default)]
struct RouteStorage {
    pair: [Route; 2],
    many: Vec<Route>,
}

type Guard<'a, K, V> = RwLockWriteGuard<'a, Table<K, V>>;

enum Guards<'a, K, V> {
    One([Guard<'a, K, V>; 1]),
    Two([Guard<'a, K, V>; 2]),
    Many(Vec<Guard<'a, K, V>>),
}
impl<'a, K, V> Guards<'a, K, V> {
    fn as_slice(&mut self) -> &mut [Guard<'a, K, V>] {
        match self {
            Self::One(one) => one,
            Self::Two(two) => two,
            Self::Many(many) => many,
        }
    }
}

// Removed records are private to this transaction until every guard is released.
// Restoring uses cached hashes and moves records back without invoking user code.
struct Removals<'a, K, V> {
    // Fields drop in declaration order. Release all guards before retiring any K/V.
    guards: Guards<'a, K, V>,
    records: Vec<(usize, Record<K, V>)>,
    committed: bool,
}

impl<K, V> Drop for Removals<'_, K, V> {
    fn drop(&mut self) {
        if !self.committed {
            let guards = self.guards.as_slice();
            for (slot, record) in self.records.drain(..) {
                guards[slot]
                    .entries
                    .insert_unique(record.hash, record, |r| r.hash);
            }
        }
    }
}

impl<K: Eq + Hash, V, S: BuildHasher> Store<K, V, S> {
    /// Atomically replace the submitted values, clearing their expiration.
    /// The last pair for an equal key wins. Empty input succeeds. The bound is
    /// checked before deduplication. Keys and values are moved without cloning.
    pub fn replace_many_owned(&self, entries: Vec<(K, V)>) -> Result<(), TooManyWriteKeys> {
        self.replace_batch(entries, |_| Ok(()))
    }

    /// Atomically remove each distinct key and return the number live at one
    /// instant under all touched locks. Expired resident entries are removed
    /// and contribute zero. Empty input returns zero. The bound is checked
    /// before deduplication.
    pub fn remove_many_owned(&self, keys: Vec<K>) -> Result<usize, TooManyWriteKeys> {
        self.remove_batch(keys, |_| Ok(()))
    }

    // Routes contain only fixed-width metadata. Keep user objects in the input
    // allocation, including superseded objects until deduplication finishes.
    fn write_routes<'a, T>(
        &self,
        inputs: &mut Vec<T>,
        key: impl Fn(&T) -> &K,
        storage: &'a mut RouteStorage,
    ) -> Result<&'a mut [Route], TooManyWriteKeys> {
        let len = inputs.len();
        if len > MAX_WRITE_KEYS {
            return Err(TooManyWriteKeys);
        }
        let routes = if len <= 2 {
            &mut storage.pair[..len]
        } else {
            storage.many.resize(len, Route::default());
            &mut storage.many
        };
        // At most half of this bounded index can be occupied. Input order
        // stays intact and a hash match is always checked with Eq.
        let mut index = [0u8; MAX_WRITE_KEYS * 2];
        let mut distinct = 0;
        for i in 0..len {
            let hash = self.hash_builder.hash_one(key(&inputs[i]));
            let previous = if len <= 2 {
                (i == 1 && routes[0].hash == hash && key(&inputs[0]) == key(&inputs[i]))
                    .then_some(0)
            } else {
                let mask = index.len() - 1;
                let mut slot = hash as usize & mask;
                loop {
                    let entry = index[slot];
                    if entry == 0 {
                        index[slot] = (distinct + 1) as u8;
                        break None;
                    }
                    let j = usize::from(entry - 1);
                    if routes[j].hash == hash && key(&inputs[j]) == key(&inputs[i]) {
                        break Some(j);
                    }
                    slot = (slot + 1) & mask;
                }
            };
            if let Some(j) = previous {
                inputs.swap(j, i);
            } else {
                inputs.swap(distinct, i);
                routes[distinct].hash = hash;
                routes[distinct].guard = self.shard_for(hash);
                distinct += 1;
            }
        }
        inputs.truncate(distinct);
        Ok(&mut routes[..distinct])
    }

    fn lock_batch(&self, routes: &mut [Route]) -> Guards<'_, K, V> {
        // The caller has handled empty input. Acquire only distinct shards and
        // always take the lower shard first, regardless of input order.
        if routes.len() <= 2 {
            let first = routes[0].guard;
            let last = routes[routes.len() - 1].guard;
            let low = first.min(last);
            let high = first.max(last);
            for r in routes {
                r.guard = usize::from(r.guard != low);
            }
            let guard = self.shards[low].0.write();
            return if low == high {
                Guards::One([guard])
            } else {
                Guards::Two([guard, self.shards[high].0.write()])
            };
        }
        // Order the locks without changing input or WAL order. The low byte
        // carries the original position back to its guard slot.
        let mut order = [0u32; MAX_WRITE_KEYS];
        let order = &mut order[..routes.len()];
        for (i, (slot, route)) in order.iter_mut().zip(routes.iter()).enumerate() {
            *slot = ((route.guard as u32) << 8) | i as u32;
        }
        order.sort_unstable();
        let mut guards = Vec::with_capacity(routes.len());
        for group in order.chunk_by(|a, b| a >> 8 == b >> 8) {
            let slot = guards.len();
            guards.push(self.shards[(group[0] >> 8) as usize].0.write());
            for &item in group {
                routes[(item & 0xff) as usize].guard = slot;
            }
        }
        Guards::Many(guards)
    }

    pub(crate) fn replace_batch<E: From<TooManyWriteKeys>>(
        &self,
        mut inputs: Vec<(K, V)>,
        commit: impl FnOnce(&[(K, V)]) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut storage = RouteStorage::default();
        let routes = self.write_routes(&mut inputs, |pair| &pair.0, &mut storage)?;
        if routes.is_empty() {
            return Ok(());
        }
        let mut locked = self.lock_batch(routes);
        let guards = locked.as_slice();
        let mut missing = [0u8; MAX_WRITE_KEYS];
        for (route, (key, _)) in routes.iter_mut().zip(&inputs) {
            route.bucket = guards[route.guard]
                .entries
                .find_bucket_index(route.hash, |r| &r.key == key);
            missing[route.guard] += u8::from(route.bucket.is_none());
        }
        for (slot, guard) in guards.iter_mut().enumerate() {
            let count = usize::from(missing[slot]);
            let entries = &mut guard.entries;
            if entries.capacity() - entries.len() < count {
                entries.reserve(count, |r| r.hash);
                for (route, (key, _)) in routes.iter_mut().zip(&inputs) {
                    if route.guard == slot && route.bucket.is_some() {
                        route.bucket = Some(
                            entries
                                .find_bucket_index(route.hash, |r| &r.key == key)
                                .unwrap(),
                        );
                    }
                }
            }
        }
        commit(&inputs)?;
        // Complete all nonstructural replacements before any insertion. The
        // input Vec now owns the old values and keys until all shards unlock.
        for (route, (_, value)) in routes.iter().zip(&mut inputs) {
            if let Some(index) = route.bucket {
                let entry = guards[route.guard].entries.get_bucket_mut(index).unwrap();
                entry.expires_at = None;
                std::mem::swap(&mut entry.value, value);
            }
        }
        // Visit missing slots backward so swap_remove can only move an already
        // processed item. No user hashing, comparison or destruction is needed.
        for (i, route) in routes.iter().enumerate().rev() {
            if route.bucket.is_none() {
                let (key, value) = inputs.swap_remove(i);
                guards[route.guard].entries.insert_unique(
                    route.hash,
                    Record {
                        hash: route.hash,
                        key,
                        value,
                        expires_at: None,
                    },
                    |r| r.hash,
                );
            }
        }
        drop(locked);
        Ok(())
    }

    pub(crate) fn remove_batch<E: From<TooManyWriteKeys>>(
        &self,
        mut inputs: Vec<K>,
        commit: impl FnOnce(&[K]) -> Result<(), E>,
    ) -> Result<usize, E> {
        let mut storage = RouteStorage::default();
        let routes = self.write_routes(&mut inputs, |key| key, &mut storage)?;
        if routes.is_empty() {
            return Ok(0);
        }
        let mut staged = Removals {
            records: Vec::with_capacity(routes.len()),
            guards: self.lock_batch(routes),
            committed: false,
        };
        let guards = staged.guards.as_slice();
        for (route, key) in routes.iter().zip(&inputs) {
            let table = &mut guards[route.guard];
            if let Ok(found) = table.entries.find_entry(route.hash, |r| &r.key == key) {
                let record = found.remove().0;
                staged.records.push((route.guard, record));
            }
        }
        let live = staged
            .records
            .iter()
            .position(|(_, record)| record.expires_at.is_some())
            .map_or(staged.records.len(), |first| {
                let now = Instant::now();
                first
                    + staged.records[first..]
                        .iter()
                        .filter(|(_, record)| record.at(now).is_some())
                        .count()
            });
        commit(&inputs)?;
        staged.committed = true;
        drop(staged);
        Ok(live)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::hash::Hasher;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::rc::Rc;
    use std::time::Duration;

    #[test]
    fn failed_or_unwinding_batch_restores_live_and_expired_records() {
        let db = Store::with_shards(0, 1);
        let now = Instant::now();
        let later = now + Duration::from_secs(3600);
        db.insert_until(1, 11, later);
        db.insert_until(2, 22, now);
        let error = db.remove_batch(vec![1, 2, 3, 1], |items| {
            assert_eq!(items.len(), 3);
            Err(TooManyWriteKeys)
        });
        assert_eq!(error, Err(TooManyWriteKeys));
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                let _: Result<_, TooManyWriteKeys> =
                    db.remove_batch(vec![1, 2], |_| panic!("encode"));
            }))
            .is_err()
        );
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                let _: Result<_, TooManyWriteKeys> =
                    db.replace_batch(vec![(1, 99), (2, 99)], |_| panic!("encode"));
            }))
            .is_err()
        );
        let table = db.shards[0].0.read();
        let mut records: Vec<_> = table
            .entries
            .iter()
            .map(|r| (r.key, r.value, r.expires_at))
            .collect();
        records.sort_unstable_by_key(|r| r.0);
        assert_eq!(records, [(1, 11, Some(later)), (2, 22, Some(now))]);
        drop(table);
        assert_eq!(db.remove_many_owned(vec![1, 2, 1, 3]), Ok(1));
        assert_eq!(db.resident_len(), 0);
    }

    // Non-Clone, non-Send generic keys force real collisions. Hash/Eq count any
    // call after the commit callback. Keys and values check all guards on drop.
    struct Key(u8, Rc<Cell<bool>>, Box<dyn Fn()>);
    impl Drop for Key {
        fn drop(&mut self) {
            self.2();
        }
    }
    impl PartialEq for Key {
        fn eq(&self, other: &Self) -> bool {
            assert!(!self.1.get(), "user Eq during publication");
            self.0 == other.0
        }
    }
    impl Eq for Key {}
    impl Hash for Key {
        fn hash<H: Hasher>(&self, state: &mut H) {
            assert!(!self.1.get(), "user Hash during publication");
            (self.0 % 3).hash(state);
        }
    }
    struct Value(Box<dyn Fn()>);
    impl Drop for Value {
        fn drop(&mut self) {
            self.0();
        }
    }

    #[test]
    fn batches_publish_without_user_comparisons_or_locked_destructors() {
        let db = Rc::new(Store::<Key, Value>::with_shards(0, 4));
        let publishing = Rc::new(Cell::new(false));
        let keys_dropped = Rc::new(Cell::new(0));
        let values_dropped = Rc::new(Cell::new(0));
        let on_drop = |counter: &Rc<Cell<usize>>| -> Box<dyn Fn()> {
            let db = Rc::downgrade(&db);
            let counter = counter.clone();
            Box::new(move || {
                if let Some(db) = db.upgrade() {
                    for shard in &db.shards {
                        assert!(
                            shard.0.try_write().is_some(),
                            "object dropped under shard guard"
                        );
                    }
                }
                counter.set(counter.get() + 1);
            })
        };
        let key = |i| Key(i, publishing.clone(), on_drop(&keys_dropped));
        let value = || Value(on_drop(&values_dropped));
        for i in 0..25 {
            db.insert(key(i), value());
        }
        let mut items: Vec<_> = (0..50).map(|i| (key(i), value())).collect();
        items.push((key(7), value()));
        let res: Result<_, TooManyWriteKeys> = db.replace_batch(items, |unique| {
            assert_eq!(unique.len(), 50);
            publishing.set(true);
            Ok(())
        });
        assert_eq!(res, Ok(()));
        assert_eq!((keys_dropped.get(), values_dropped.get()), (26, 26));
        publishing.set(false);
        let deleted: Result<_, TooManyWriteKeys> =
            db.remove_batch((0..55).map(key).collect(), |unique| {
                assert_eq!(unique.len(), 55);
                publishing.set(true);
                Ok(())
            });
        assert_eq!(deleted, Ok(50));
        assert_eq!(db.resident_len(), 0);
        assert_eq!((keys_dropped.get(), values_dropped.get()), (131, 76));
        publishing.set(false);
        db.insert(key(1), value());
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                let _: Result<_, TooManyWriteKeys> =
                    db.remove_batch(vec![key(1)], |_| panic!("encode"));
            }))
            .is_err()
        );
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                let _: Result<_, TooManyWriteKeys> =
                    db.replace_batch(vec![(key(1), value())], |_| panic!("encode"));
            }))
            .is_err()
        );
        assert_eq!(db.resident_len(), 1);
        assert_eq!((keys_dropped.get(), values_dropped.get()), (133, 77));
    }
}
