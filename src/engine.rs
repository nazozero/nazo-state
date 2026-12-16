use crate::{ByteStore, Codec, TypedStore};
use crate::{Keyspace, native::Native};
use parking_lot::Mutex;
use std::any::TypeId;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

#[derive(Default)]
struct Collection {
    bytes: Arc<ByteStore>,
    schema: Option<(TypeId, TypeId)>,
}

/// A registry of named byte collections. Opening a handle is the only
/// operation that locks this registry. Individual operations lock only the
/// touched shards of their collection.
///
/// ```
/// use nazo_state::NazoState;
/// let db = NazoState::new();
/// let users = db.collection::<u64, str>("users");
/// users.set(&7, "Ada")?;
/// assert!(users.read(&7, |u| u == Some("Ada"))?);
/// let raw = db.bytes("users");
/// assert!(raw.read(&7_u64.to_le_bytes(), |v| v == Some(&b"Ada"[..])));
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Default)]
pub struct NazoState {
    channels: OnceLock<crate::pubsub::PubSub>,
    default_db: OnceLock<Native<Keyspace<Arc<ByteStore>>>>,
    collections: Mutex<HashMap<String, Collection>>,
}

impl NazoState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Open a numeric Redis-style database. Handles can outlive the registry.
    /// Selecting the maximum id costs exactly as much as selecting DB 1.
    pub fn select(&self, id: u64) -> Native<Keyspace<Arc<ByteStore>>> {
        self.backend().sibling(id)
    }

    /// Publish on a channel shared across this instance's numeric databases.
    pub fn publish(&self, channel: &[u8], payload: &[u8]) -> usize {
        self.channels
            .get()
            .map_or(0, |broker| broker.publish(channel, payload))
    }

    /// Subscribe with a bounded inbox. Additional channels use the same inbox.
    pub fn subscribe(&self, channel: &[u8], byte_budget: usize) -> crate::pubsub::Subscription {
        let mut subscription = self
            .channels
            .get_or_init(Default::default)
            .subscriber(byte_budget, || {});
        subscription.subscribe(channel);
        subscription
    }

    /// Subscribe to a binary Redis glob on the same instance-wide broker.
    pub fn psubscribe(&self, pattern: &[u8], byte_budget: usize) -> crate::pubsub::Subscription {
        let mut subscription = self
            .channels
            .get_or_init(Default::default)
            .subscriber(byte_budget, || {});
        subscription.psubscribe(pattern);
        subscription
    }

    fn with_collection<R>(&self, name: &str, open: impl FnOnce(&mut Collection) -> R) -> R {
        let mut collections = self.collections.lock();
        if let Some(existing) = collections.get_mut(name) {
            return open(existing);
        }
        open(collections.entry(name.to_owned()).or_default())
    }

    /// Open a typed view. A name can declare one pair of Rust codec types.
    /// Opening it with incompatible codec types panics. Raw byte access on
    /// the same name shares the collection, in either opening order.
    pub fn collection<K, V>(&self, name: &str) -> TypedStore<K, V>
    where
        K: Codec + ?Sized + 'static,
        V: Codec + ?Sized + 'static,
    {
        self.with_collection(name, |collection| {
            let requested = (TypeId::of::<K>(), TypeId::of::<V>());
            assert_eq!(
                *collection.schema.get_or_insert(requested),
                requested,
                "collection {name:?} already has different key or value codecs"
            );
            TypedStore::from_bytes(Arc::clone(&collection.bytes))
        })
    }

    /// Open a direct binary handle. This also permits inspection, repair, and
    /// interoperation with another implementation of a collection's wire schema.
    pub fn bytes(&self, name: &str) -> Arc<ByteStore> {
        self.with_collection(name, |collection| Arc::clone(&collection.bytes))
    }
}

impl std::ops::Deref for NazoState {
    type Target = Native<Keyspace<Arc<ByteStore>>>;

    fn deref(&self) -> &Self::Target {
        self.default_db
            .get_or_init(|| Keyspace::select(Arc::<ByteStore>::default(), 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_raw_and_typed_opens_share_a_collection() {
        let db = NazoState::new();
        let gate = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for i in 0..4u64 {
                let db = &db;
                let gate = &gate;
                scope.spawn(move || {
                    gate.wait();
                    if i % 2 == 0 {
                        db.collection::<u64, u64>("ids").set(&i, &i).unwrap();
                    } else {
                        db.bytes("ids").set(&i.to_le_bytes(), &i.to_le_bytes());
                    }
                });
            }
        });
        let ids = db.collection::<u64, u64>("ids");
        let raw = db.bytes("ids");
        assert!(std::ptr::eq(ids.raw(), Arc::as_ptr(&raw)));
        for i in 0..4u64 {
            assert_eq!(ids.read(&i, |v| v).unwrap(), Some(i));
        }
        assert!(!db.bytes("other").contains_key(&0u64.to_le_bytes()));
        drop(db);
        assert_eq!(ids.read(&3, |v| v).unwrap(), Some(3));
    }

    #[test]
    fn a_conflicting_typed_open_preserves_the_original_collection() {
        let db = NazoState::new();
        db.bytes("ids").set(&1u64.to_le_bytes(), b"one");
        let ids = db.collection::<u64, str>("ids");
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                db.collection::<u64, u32>("ids");
            }))
            .is_err()
        );
        assert!(ids.read(&1, |v| v == Some("one")).unwrap());
    }
}
