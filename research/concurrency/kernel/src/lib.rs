//! Restricted fixed-cell concurrency experiment, not the state-engine API.
//!
//! Known ingredients: ordered two-phase reservation and versioned double collect.
//! Values are u32; identities never change, and cells are never reclaimed. No TTL,
//! dynamic keys, arbitrary native borrows, WAL, lock-freedom or novelty is claimed.
#![forbid(unsafe_code)]

use parking_lot::RwLock;
use std::sync::atomic::{AtomicU64, Ordering};

mod split;
pub use split::SplitCells;

const LOCKED: u64 = 1 << 63;
const MAX_GENERATION: u64 = (1 << 31) - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Duplicate,
    OutOfBounds,
    GenerationExhausted,
}

// Equal cell alignment in both kernels isolates synchronization from false sharing.
#[repr(align(64))]
struct Line<T>(T);

fn order<const N: usize>(keys: [usize; N], len: usize) -> Result<[(usize, usize); N], Error> {
    if keys.iter().any(|&key| key >= len) {
        return Err(Error::OutOfBounds);
    }
    let mut ordered = std::array::from_fn(|i| (keys[i], i));
    ordered.sort_unstable_by_key(|&(key, _)| key);
    if ordered.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err(Error::Duplicate);
    }
    Ok(ordered)
}

fn pause(attempt: &mut usize) {
    *attempt = attempt.wrapping_add(1);
    if *attempt & 63 == 0 {
        std::thread::yield_now();
    } else {
        std::hint::spin_loop();
    }
}

/// Per-cell packed state. SC=true is the sequentially consistent reference.
/// SC=false is a REJECTED Acquire/Release variant retained for falsification.
/// Two readers can accept contradictory IRIW snapshots of independent writers.
/// Passing local invariant stress tests is not sufficient for linearizability.
pub struct AtomicCells<const SC: bool> {
    cells: Box<[Line<AtomicU64>]>,
}

impl<const SC: bool> AtomicCells<SC> {
    pub fn new(values: impl IntoIterator<Item = u32>) -> Self {
        Self {
            cells: values
                .into_iter()
                .map(|value| Line(AtomicU64::new(u64::from(value))))
                .collect(),
        }
    }

    const LOAD: Ordering = if SC {
        Ordering::SeqCst
    } else {
        Ordering::Acquire
    };
    const STORE: Ordering = if SC {
        Ordering::SeqCst
    } else {
        Ordering::Release
    };
    const CAS: Ordering = if SC {
        Ordering::SeqCst
    } else {
        Ordering::AcqRel
    };

    pub fn read(&self, key: usize) -> u32 {
        let mut attempts = 0;
        loop {
            let word = self.cells[key].0.load(Self::LOAD);
            if word & LOCKED == 0 {
                return word as u32;
            }
            pause(&mut attempts);
        }
    }

    /// One bounded attempt; None means an active writer or a changed generation.
    /// A returned array is owned scalar data, not an arbitrary-value borrowed read.
    pub fn try_snapshot<const N: usize>(&self, keys: [usize; N]) -> Option<[u32; N]> {
        let first = keys.map(|key| self.cells[key].0.load(Self::LOAD));
        if first.iter().any(|word| word & LOCKED != 0) {
            return None;
        }
        for i in 0..N {
            if self.cells[keys[i]].0.load(Self::LOAD) != first[i] {
                return None;
            }
        }
        Some(first.map(|word| word as u32))
    }

    pub fn snapshot<const N: usize>(&self, keys: [usize; N]) -> [u32; N] {
        let mut attempts = 0;
        loop {
            if let Some(values) = self.try_snapshot(keys) {
                return values;
            }
            pause(&mut attempts);
        }
    }

    /// Execute the callback once, after the complete footprint is reserved.
    /// A callback panic restores all original words. Generations never wrap.
    /// Callbacks must not re-enter this object or wait on their own reserved cells.
    pub fn transaction<const N: usize, R>(
        &self,
        keys: [usize; N],
        update: impl FnOnce([u32; N]) -> ([u32; N], R),
    ) -> Result<R, Error> {
        let ordered = order(keys, self.cells.len())?;
        let mut reservation = Reservation::<N, SC> {
            owner: self,
            words: [0; N],
            ordered,
            held: 0,
        };
        let mut old = [0; N];
        let mut attempts = 0;
        for (position, &(key, input)) in reservation.ordered.iter().enumerate() {
            loop {
                let word = self.cells[key].0.load(Self::LOAD);
                if word & LOCKED != 0 {
                    pause(&mut attempts);
                    continue;
                }
                if word >> 32 == MAX_GENERATION {
                    return Err(Error::GenerationExhausted);
                }
                if self.cells[key]
                    .0
                    .compare_exchange_weak(word, word | LOCKED, Self::CAS, Self::LOAD)
                    .is_ok()
                {
                    reservation.words[position] = word;
                    reservation.held += 1;
                    old[input] = word as u32;
                    break;
                }
                pause(&mut attempts);
            }
        }
        let (new, result) = update(old);
        // All fallible/user work precedes the first visible store.
        for (position, &(key, input)) in reservation.ordered.iter().enumerate() {
            let generation = (reservation.words[position] >> 32) + 1;
            self.cells[key]
                .0
                .store((generation << 32) | u64::from(new[input]), Self::STORE);
        }
        reservation.held = 0;
        Ok(result)
    }

    pub fn storage_bytes(&self) -> usize {
        std::mem::size_of_val(&*self.cells)
    }
}

struct Reservation<'a, const N: usize, const SC: bool> {
    owner: &'a AtomicCells<SC>,
    words: [u64; N],
    ordered: [(usize, usize); N],
    held: usize,
}

impl<const N: usize, const SC: bool> Drop for Reservation<'_, N, SC> {
    fn drop(&mut self) {
        for position in 0..self.held {
            self.owner.cells[self.ordered[position].0]
                .0
                .store(self.words[position], AtomicCells::<SC>::STORE);
        }
    }
}

/// Equal-footprint baseline: native per-cell reader/writer locks in the same order.
pub struct LockedCells {
    cells: Box<[Line<RwLock<u32>>]>,
}

impl LockedCells {
    pub fn new(values: impl IntoIterator<Item = u32>) -> Self {
        Self {
            cells: values
                .into_iter()
                .map(|value| Line(RwLock::new(value)))
                .collect(),
        }
    }

    pub fn read(&self, key: usize) -> u32 {
        *self.cells[key].0.read()
    }

    pub fn snapshot<const N: usize>(&self, keys: [usize; N]) -> [u32; N] {
        let ordered = order(keys, self.cells.len()).unwrap();
        let held = ordered.map(|(key, _)| self.cells[key].0.read());
        let mut values = [0; N];
        for (position, &(_, input)) in ordered.iter().enumerate() {
            values[input] = *held[position];
        }
        values
    }

    pub fn transaction<const N: usize, R>(
        &self,
        keys: [usize; N],
        update: impl FnOnce([u32; N]) -> ([u32; N], R),
    ) -> Result<R, Error> {
        let ordered = order(keys, self.cells.len())?;
        let mut held = ordered.map(|(key, _)| self.cells[key].0.write());
        let mut old = [0; N];
        for (position, &(_, input)) in ordered.iter().enumerate() {
            old[input] = *held[position];
        }
        let (new, result) = update(old);
        for (position, &(_, input)) in ordered.iter().enumerate() {
            *held[position] = new[input];
        }
        Ok(result)
    }

    pub fn storage_bytes(&self) -> usize {
        std::mem::size_of_val(&*self.cells)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Barrier;

    fn stress<const SC: bool>() {
        let cells = AtomicCells::<SC>::new([0; 4]);
        let barrier = Barrier::new(5);
        std::thread::scope(|scope| {
            for thread in 0..4 {
                let cells = &cells;
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    for index in 0..10_000 {
                        let pair = ((index + thread) & 1) * 2;
                        if thread & 1 == 0 {
                            let [a, b] = cells.snapshot([pair, pair + 1]);
                            assert_eq!(a, b);
                        } else {
                            cells
                                .transaction([pair + 1, pair], |[a, b]| ([a + 1, b + 1], ()))
                                .unwrap();
                        }
                    }
                });
            }
            barrier.wait();
        });
        assert_eq!(cells.snapshot([0, 1, 2, 3]), [10_000; 4]);
    }

    #[test]
    fn native_stress_sc() {
        stress::<true>();
    }

    #[test]
    fn native_stress_acquire_release() {
        stress::<false>();
    }

    #[test]
    fn panic_duplicate_and_exhaustion_never_publish_partial_changes() {
        let cells = AtomicCells::<true>::new([1, 2]);
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                cells.transaction([0, 1], |_| -> ([u32; 2], ()) { panic!("callback") })
            }))
            .is_err()
        );
        assert_eq!(cells.snapshot([0, 1]), [1, 2]);
        assert_eq!(
            cells.transaction::<2, ()>([1, 1], |_| panic!()),
            Err(Error::Duplicate)
        );
        cells.cells[1]
            .0
            .store((MAX_GENERATION << 32) | 2, Ordering::SeqCst);
        assert_eq!(
            cells.transaction::<2, ()>([0, 1], |_| panic!()),
            Err(Error::GenerationExhausted)
        );
        assert_eq!(cells.snapshot([0, 1]), [1, 2]);
        cells.transaction([0], |[a]| ([a + 1], ())).unwrap();
        assert_eq!(cells.read(0), 2);
    }

    #[test]
    fn callback_runs_once_and_input_order_is_preserved() {
        let cells = AtomicCells::<false>::new([3, 7]);
        let mut calls = 0;
        assert_eq!(
            cells
                .transaction([1, 0], |old| {
                    calls += 1;
                    assert_eq!(old, [7, 3]);
                    ([9, 5], old)
                })
                .unwrap(),
            [7, 3]
        );
        assert_eq!(calls, 1);
        assert_eq!(cells.snapshot([0, 1]), [5, 9]);
    }
}
