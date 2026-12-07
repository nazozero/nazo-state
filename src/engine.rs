use crate::{ByteStore, Codec, TypedStore};
use parking_lot::Mutex;
use std::any::TypeId;
use std::collections::HashMap;
use std::sync::Arc;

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
    collections: Mutex<HashMap<String, Collection>>,
}

impl NazoState {
    pub fn new() -> Self {
        Self::default()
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
