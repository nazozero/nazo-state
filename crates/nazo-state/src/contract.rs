use crate::time::Instant;
use std::fmt;

/// An immutable entry observed by an update or transaction.
pub struct EntryRef<'a, V: ?Sized> {
    /// Storage bytes backing this view: its occupied row/slot and owned buffer
    /// capacities. Shared table slack is accounted for by MemoryUsage instead.
    /// Zero is reserved for externally supplied views without allocation data.
    pub allocated_bytes: usize,
    /// Protection from eviction; ordinary value replacement preserves this key metadata.
    pub no_evict: bool,
    /// Volatile access metadata. Zero means that access tracking is disabled.
    /// This shares the padding of the borrowed view and never enlarges stored rows.
    pub access_word: u32,
    /// A borrowed access counter, valid under the same row guard as the value.
    /// Transaction runtimes use this to record each logical read without
    /// acquiring a storage lock again.
    pub access: Option<crate::AccessRef<'a>>,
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

    pub(crate) fn map<U>(self, map: impl FnOnce(V) -> U) -> Change<U> {
        match self {
            Self::Keep => Change::Keep,
            Self::Delete => Change::Delete,
            Self::Put { value, expires_at } => Change::Put {
                value: map(value),
                expires_at,
            },
        }
    }
}

/// A byte transaction may replace a value or edit only its deadline.
#[derive(Debug)]
pub enum TransactionEdit {
    /// Publish an updated volatile access word for an unchanged live row
    /// without modifying its value, deadline, observers, or WAL.
    #[doc(hidden)]
    Access(u32),
    /// A scope-owned member effect. Only valid against a locked native predecessor.
    #[doc(hidden)]
    ContainerDelta(Box<crate::native::ContainerDelta>),
    /// A final delete can represent a create followed by a delete in the
    /// private view. It publishes a write even for a previously absent key.
    /// Use Change::Keep for a conditional delete that missed.
    Value(Change<Vec<u8>>),
    /// Apply prepared fixed-length replacements to a live predecessor. Its
    /// expiration and eviction protection remain unchanged. The owning
    /// transaction validates every patch before journaling or publishing any
    /// edit; access state is volatile and is never part of recovery.
    Patch {
        patch: crate::BytePatch,
        access: crate::AccessMetadata,
    },
    /// Replace a complete object, explicitly transferring its key metadata.
    Put {
        value: Vec<u8>,
        expires_at: Option<Instant>,
        no_evict: bool,
        /// Volatile access state of a private command image; never journaled.
        access: crate::AccessMetadata,
    },
    /// Change eviction protection of an existing key without copying its value.
    Metadata {
        expires_at: Option<Instant>,
        no_evict: bool,
    },
    /// Invalidate observers without changing the value, deadline or WAL. This
    /// models a write-open operation even when its subsequent edit is a no-op.
    Touch,
    Expiration(Option<Instant>),
    /// Persist a different representation of the same logical value. The key
    /// must exist and its deadline must be preserved. WATCH remains valid.
    Representation {
        value: Vec<u8>,
        expires_at: Option<Instant>,
    },
}

impl From<Change<Vec<u8>>> for TransactionEdit {
    fn from(value: Change<Vec<u8>>) -> Self {
        Self::Value(value)
    }
}

impl TransactionEdit {
    pub(crate) fn validate(
        edits: &[Self],
        rows: &[Option<EntryRef<'_, [u8]>>],
    ) -> std::io::Result<()> {
        if edits.len() != rows.len()
            || edits.iter().zip(rows).any(|(edit, row)| match edit {
                Self::ContainerDelta(_) | Self::Access(_) => true,
                Self::Expiration(_) | Self::Metadata { .. } => row.is_none(),
                Self::Representation { expires_at, .. } => {
                    row.is_none_or(|entry| entry.expires_at != *expires_at)
                }
                Self::Patch { patch, .. } => {
                    row.is_none_or(|entry| patch.validate(entry.value).is_err())
                }
                Self::Value(_) | Self::Put { .. } | Self::Touch => false,
            })
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid transaction edits",
            ));
        }
        Ok(())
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
/// Explicit shard counts override this choice. Lock sharding does not change the WAL format.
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
impl TooManyWriteKeys {
    pub(crate) fn check(count: usize) -> std::io::Result<()> {
        if count > MAX_WRITE_KEYS {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, Self));
        }
        Ok(())
    }
}
impl fmt::Display for TooManyWriteKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "atomic batch accepts at most {MAX_WRITE_KEYS} positions")
    }
}
impl std::error::Error for TooManyWriteKeys {}
