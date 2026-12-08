use std::{fmt, time::Instant};

/// An immutable entry observed by an update or transaction.
pub struct EntryRef<'a, V: ?Sized> {
    pub value: &'a V,
    pub expires_at: Option<Instant>,
}
impl<V: ?Sized> Copy for EntryRef<'_, V> {}
impl<V: ?Sized> Clone for EntryRef<'_, V> {
    fn clone(&self) -> Self {
        *self
    }
}

/// A staged change. Constructing a change does not mutate the store.
#[derive(Debug)]
pub enum Change<V> {
    Keep,
    Put {
        value: V,
        expires_at: Option<Instant>,
    },
    Delete,
}
impl<V> Change<V> {
    /// Replace the value and remove any previous expiration.
    pub fn set(value: V) -> Self {
        Self::Put {
            value,
            expires_at: None,
        }
    }
    /// Replace the value with an exclusive monotonic deadline.
    pub fn until(value: V, deadline: Instant) -> Self {
        Self::Put {
            value,
            expires_at: Some(deadline),
        }
    }
}

/// Maximum number of input positions in one dynamic atomic read, including repeats.
pub const MAX_READ_KEYS: usize = 64;

/// The submitted slice exceeds [`MAX_READ_KEYS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooManyKeys;
impl fmt::Display for TooManyKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "atomic read accepts at most {MAX_READ_KEYS} keys")
    }
}
impl std::error::Error for TooManyKeys {}

/// A transaction declared the same logical key more than once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuplicateKey;
impl fmt::Display for DuplicateKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("transaction keys must be distinct")
    }
}
impl std::error::Error for DuplicateKey {}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SweepStats {
    /// Number of shard positions covered, including shards known not to be due.
    pub shards: usize,
    /// Number of table entries examined in due shards.
    pub examined: usize,
    pub removed: usize,
}

/// Default number of in-memory lock domains. Chosen once when opening a store.
/// Explicit shard counts and the on-disk sharded-byte layout are independent.
pub fn default_shard_count() -> usize {
    if std::thread::available_parallelism().is_ok_and(|cpus| cpus.get() == 1) {
        8
    } else {
        256
    }
}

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
