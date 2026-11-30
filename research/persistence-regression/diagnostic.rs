//! Benchmark-only per-thread stage observations, enabled solely by `diagnostic`.
//!
//! Array columns returned by `take`, all durations in nanoseconds:
//! 0 precommit; 1 serialization; 2 initial queue-lock acquisition;
//! 3 frame preparation + submission; 4 fdatasync; 5 leader finish;
//! 6 whole committer append; 7 leader count; 8 leader batch frame count;
//! 9 Condvar wait + lock reacquisition; 10 whole durable change/transaction;
//! 11 Condvar wait count.
//!
//! Columns 6, 9 and 10 are inclusive and overlap the other durations. A follower
//! has no local sync duration; waiting for another thread's sync is observed in
//! column 9. A caller that initially waits can later become leader. Column 8 is
//! the number of all frames that this caller led, not the number it submitted.
//! The prepared-frame candidate computes CRC while serializing (column 1);
//! historical variants compute CRC inside column 3. Compare 1 + 3 when locating
//! work moved across that boundary. Precommit ends at the commit closure, or at
//! method exit for a no-op/error that never reaches that closure.
//!
//! Instrumentation itself changes CPU cost and scheduling. This module uses no
//! shared atomics, allocation, synchronization, logging or global sample list.
//! The normal executable does not compile this module or its call sites.

use std::cell::Cell;
use std::time::Instant;

thread_local! {
    static METRICS: Cell<[u64; 12]> = const { Cell::new([0; 12]) };
}

/// Read this thread's accumulated observations and reset every column.
///
/// The benchmark calls this before its start barrier, then immediately after
/// fixing each operation's complete service duration. Calls must stay on the
/// same worker thread as the corresponding store operation.
#[doc(hidden)]
pub fn take() -> [u64; 12] {
    METRICS.with(|metrics| metrics.replace([0; 12]))
}

#[inline]
pub(crate) fn add(column: usize, value: u64) {
    METRICS.with(|metrics| {
        let mut values = metrics.get();
        values[column] = values[column].saturating_add(value);
        metrics.set(values);
    });
}

/// RAII keeps early error returns in the same observed interval.
pub(crate) struct Timer {
    column: usize,
    started: Instant,
}

impl Timer {
    #[inline]
    pub(crate) fn start(column: usize) -> Self {
        Self {
            column,
            started: Instant::now(),
        }
    }
}

impl Drop for Timer {
    #[inline]
    fn drop(&mut self) {
        let nanos = self.started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
        add(self.column, nanos);
    }
}
