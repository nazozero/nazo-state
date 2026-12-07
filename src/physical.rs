pub(crate) mod time;
use hashbrown::HashTable;
use parking_lot::RwLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

pub(crate) struct Rows<R, M = ()> {
    pub(crate) entries: HashTable<R>,
    pub(crate) metadata: M,
}

impl<R, M> Rows<R, M> {
    #[inline]
    pub(crate) fn lookup(&self, hash: u64, matches: impl FnMut(&R) -> bool) -> Option<&R> {
        self.entries.find(hash, matches)
    }
}

#[inline]
pub(crate) fn shard_id(hash: u64, shards: usize) -> usize {
    ((hash >> 32) as usize) & (shards - 1)
}

// Infinity is distinct from the largest finite lower bound. Deadlines before
// the origin and beyond the encoding range conservatively become due early.
pub(crate) const NO_EXPIRY: u64 = u64::MAX;

#[inline]
pub(crate) fn expiry_tick(origin: Instant, instant: Instant) -> u64 {
    instant
        .checked_duration_since(origin)
        .unwrap_or_default()
        .as_nanos()
        .min(u128::from(NO_EXPIRY - 1)) as u64
}

impl<R, M: Default> Rows<R, M> {
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self::with_metadata(capacity, M::default())
    }
}
impl<R, M> Rows<R, M> {
    pub(crate) fn with_metadata(capacity: usize, metadata: M) -> Self {
        Self {
            entries: HashTable::with_capacity(capacity),
            metadata,
        }
    }
}
#[repr(align(128))]
pub(crate) struct Shard<T>(pub(crate) RwLock<T>, pub(crate) AtomicU64);

impl<T> Shard<T> {
    pub(crate) fn new(table: T) -> Self {
        Self(RwLock::new(table), AtomicU64::new(NO_EXPIRY))
    }
    // Called only while this shard's write guard is held. There is no competing
    // publisher, so lowering the bound needs no atomic read-modify-write.
    #[inline]
    pub(crate) fn note_expiry(&self, origin: Instant, deadline: Option<Instant>) {
        if let Some(deadline) = deadline {
            let tick = expiry_tick(origin, deadline);
            if tick < self.1.load(Ordering::Relaxed) {
                self.1.store(tick, Ordering::Release);
            }
        }
    }
}
