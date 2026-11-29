//! Discrete expiry coordination experiments. Fixed slots, explicit observation
//! instants and native ownership; not an arbitrary-key or durable storage engine.
//! Callbacks must not reenter the same store. They may otherwise introduce
//! self-deadlock or cross-slot lock cycles not controlled by this protocol.
#![forbid(unsafe_code)]

pub mod inbox;
pub mod scan;
pub mod tree;

/// Reserved index sentinel. Finite deadlines are strictly below this value.
pub const NEVER: u64 = u64::MAX;

#[derive(Debug)]
pub struct Record<V> {
    pub value: V,
    pub deadline: Option<u64>,
}

impl<V> Record<V> {
    pub fn is_live(&self, now: u64) -> bool {
        self.deadline.is_none_or(|deadline| deadline > now)
    }
}

#[derive(Debug)]
pub enum Change<V> {
    Keep,
    Put(V, Option<u64>),
    Delete,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SweepStats {
    pub examined: usize,
    pub removed: usize,
    pub repaired: usize,
    pub index_probes: usize,
    pub notifications: usize,
}

pub fn encode_deadline(deadline: Option<u64>) -> u64 {
    assert!(deadline != Some(NEVER), "u64::MAX is reserved for infinity");
    deadline.unwrap_or(NEVER)
}

/// User callbacks run before mutation, and retired values are destroyed after
/// unlocking. Recovering a poisoned guard therefore preserves the invariants
/// after a callback panic; this is not a general license to ignore poisoning.
pub fn unpoison<T>(result: std::sync::LockResult<T>) -> T {
    result.unwrap_or_else(std::sync::PoisonError::into_inner)
}
