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

pub(crate) struct WriteItem<T> {
    pub(crate) input: T,
    hash: u64,
    guard: usize,
    bucket: Option<usize>,
}

type Guard<'a, K, V> = RwLockWriteGuard<'a, Table<K, V>>;

// Removed records are private to this transaction until every guard is released.
// Restoring uses cached hashes and moves records back without invoking user code.
struct Removals<'a, K, V> {
    // Fields drop in declaration order. Release all guards before retiring any K/V.
    guards: Vec<Guard<'a, K, V>>,
    records: Vec<(usize, Record<K, V>)>,
    committed: bool,
}

impl<K, V> Drop for Removals<'_, K, V> {
    fn drop(&mut self) {
        if !self.committed {
            for (slot, record) in self.records.drain(..) {
                self.guards[slot]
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

    fn write_items<T>(
        &self,
        inputs: Vec<T>,
        key: impl Fn(&T) -> &K,
    ) -> Result<Vec<WriteItem<T>>, TooManyWriteKeys> {
        if inputs.len() > MAX_WRITE_KEYS {
            return Err(TooManyWriteKeys);
        }
        let mut items: Vec<WriteItem<T>> = Vec::with_capacity(inputs.len());
        for input in inputs {
            let hash = self.hash_builder.hash_one(key(&input));
            if let Some(previous) = items
                .iter_mut()
                .find(|i| i.hash == hash && key(&i.input) == key(&input))
            {
                previous.input = input;
            } else {
                items.push(WriteItem {
                    input,
                    hash,
                    guard: self.shard_for(hash),
                    bucket: None,
                });
            }
        }
        Ok(items)
    }

    fn lock_batch<T>(&self, items: &mut [WriteItem<T>]) -> Vec<Guard<'_, K, V>> {
        // Reorder routes only. The item order also determines WAL record order.
        let mut routes = [0u32; MAX_WRITE_KEYS];
        let routes = &mut routes[..items.len()];
        for (position, (route, item)) in routes.iter_mut().zip(items.iter()).enumerate() {
            *route = ((item.guard as u32) << 8) | position as u32;
        }
        routes.sort_unstable();
        let mut guards = Vec::with_capacity(items.len());
        for group in routes.chunk_by(|a, b| a >> 8 == b >> 8) {
            let slot = guards.len();
            guards.push(self.shards[(group[0] >> 8) as usize].0.write());
            for &route in group {
                items[(route & 0xff) as usize].guard = slot;
            }
        }
        guards
    }

    pub(crate) fn replace_batch<E: From<TooManyWriteKeys>>(
        &self,
        inputs: Vec<(K, V)>,
        commit: impl FnOnce(&[WriteItem<(K, V)>]) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut items = self.write_items(inputs, |pair| &pair.0)?;
        if items.is_empty() {
            return Ok(());
        }
        let mut retired = Vec::with_capacity(items.len());
        let mut guards = self.lock_batch(&mut items);
        let mut missing = vec![0; guards.len()];
        for item in &mut items {
            let entries = &guards[item.guard].entries;
            item.bucket = entries.find_bucket_index(item.hash, |r| r.key == item.input.0);
            missing[item.guard] += usize::from(item.bucket.is_none());
        }
        for (slot, count) in missing.into_iter().enumerate() {
            let entries = &mut guards[slot].entries;
            if entries.capacity() - entries.len() < count {
                entries.reserve(count, |r| r.hash);
                // Reservation may relocate existing buckets. Only the previously
                // present keys in this table need fresh indices.
                for item in items
                    .iter_mut()
                    .filter(|i| i.guard == slot && i.bucket.is_some())
                {
                    item.bucket = Some(
                        entries
                            .find_bucket_index(item.hash, |r| r.key == item.input.0)
                            .unwrap(),
                    );
                }
            }
        }
        commit(&items)?;
        // Replace every existing value before the first structural insertion.
        // No user hashing, comparison, serialization or destructor during publish.
        items.sort_unstable_by_key(|i| i.bucket.is_none());
        for item in items {
            let entries = &mut guards[item.guard].entries;
            let (key, value) = item.input;
            if let Some(index) = item.bucket {
                let previous = entries.get_bucket_mut(index).unwrap();
                previous.expires_at = None;
                retired.push((key, std::mem::replace(&mut previous.value, value)));
            } else {
                entries.insert_unique(
                    item.hash,
                    Record {
                        hash: item.hash,
                        key,
                        value,
                        expires_at: None,
                    },
                    |r| r.hash,
                );
            }
        }
        drop(guards);
        Ok(())
    }

    pub(crate) fn remove_batch<E: From<TooManyWriteKeys>>(
        &self,
        inputs: Vec<K>,
        commit: impl FnOnce(&[WriteItem<K>]) -> Result<(), E>,
    ) -> Result<usize, E> {
        let mut items = self.write_items(inputs, |key| key)?;
        if items.is_empty() {
            return Ok(0);
        }
        let mut staged = Removals {
            records: Vec::with_capacity(items.len()),
            guards: self.lock_batch(&mut items),
            committed: false,
        };
        let now = Instant::now();
        let mut live = 0;
        for item in &items {
            let table = &mut staged.guards[item.guard];
            if let Ok(found) = table.entries.find_entry(item.hash, |r| r.key == item.input) {
                let record = found.remove().0;
                live += usize::from(record.at(now).is_some());
                staged.records.push((item.guard, record));
            }
        }
        commit(&items)?;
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
