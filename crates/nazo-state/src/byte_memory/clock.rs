//! Shared clock types keep callback and result types out of table algorithms.
use crate::time::Instant;

// Constructing either clock does not observe time. A snapshot keeps its first
// requested time in the caller's existing cache, including a supplied time.
#[inline]
pub(super) fn cached(at: &mut Option<Instant>) -> impl FnMut() -> Instant {
    move || *at.get_or_insert_with(Instant::now)
}

#[inline]
pub(super) fn fixed(at: &Instant) -> impl Fn() -> Instant {
    move || *at
}

#[cfg(test)]
#[path = "../../tests/unit/byte_memory/clock.rs"]
mod tests;
