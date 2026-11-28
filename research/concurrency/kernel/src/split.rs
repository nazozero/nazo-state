//! Expanded-generation fixed-scalar control, not a generic storage engine.
//!
//! A cell separates its `u32` atomic payload from a 63-bit generation and writer
//! bit in an atomic stamp. Every atomic operation is SeqCst. Storage identities
//! never change, so this experiment has no allocation reclamation or borrowed
//! arbitrary-value lifetime problem. It is an established version-validation
//! construction, not a novelty claim or a lock-free/wait-free implementation.
//!
//! A successful point read uses three loads; a successful k-cell snapshot uses
//! 3k loads. A writer uses an initial stamp load, one successful reservation CAS, an old-payload load,
//! a payload store, and a publication store per cell. Relative to packed cells,
//! the extra SC payload store and extra read loads buy 63 nonwrapping generation
//! bits while preserving the same `u32` values and 64-byte cell footprint.

use super::{Error, order, pause};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};

const LOCKED: u64 = 1 << 63;
const MAX_GENERATION: u64 = LOCKED - 1;

#[repr(align(64))]
struct Cell {
    stamp: AtomicU64,
    value: AtomicU32,
}

/// Separate SC stamp and payload, with fixed identities and owned scalar results.
///
/// Writers reserve the complete sorted footprint before invoking a callback.
/// Payloads change only after the callback returns, while all stamps are locked.
/// All payload stores precede the first unlocked generation publication. A reader
/// accepts only unchanged, unlocked stamps surrounding all its payload loads.
///
/// Callbacks must not re-enter this object or wait on their own reserved cells.
/// A stalled writer can block those cells and readers can retry indefinitely.
pub struct SplitCells {
    cells: Box<[Cell]>,
}

impl SplitCells {
    pub fn new(values: impl IntoIterator<Item = u32>) -> Self {
        Self {
            cells: values
                .into_iter()
                .map(|value| Cell {
                    stamp: AtomicU64::new(0),
                    value: AtomicU32::new(value),
                })
                .collect(),
        }
    }

    pub fn read(&self, key: usize) -> u32 {
        let cell = &self.cells[key];
        let mut attempts = 0;
        loop {
            let first = cell.stamp.load(SeqCst);
            if first & LOCKED == 0 {
                let value = cell.value.load(SeqCst);
                if cell.stamp.load(SeqCst) == first {
                    return value;
                }
            }
            pause(&mut attempts);
        }
    }

    /// One bounded attempt. Failure means a reserved or changed cell was seen.
    ///
    /// The collection order is all stamps, all payloads, then all stamps. With
    /// SC atomics and no generation reuse, an accepted snapshot has a common
    /// payload-stable interval containing every payload load. An aborted
    /// reservation may toggle a lock bit and restore it, but never writes data.
    pub fn try_snapshot<const N: usize>(&self, keys: [usize; N]) -> Option<[u32; N]> {
        let cells = keys.map(|key| &self.cells[key]);
        let first = cells.map(|cell| cell.stamp.load(SeqCst));
        if first.iter().any(|stamp| stamp & LOCKED != 0) {
            return None;
        }
        let values = cells.map(|cell| cell.value.load(SeqCst));
        let second = cells.map(|cell| cell.stamp.load(SeqCst));
        (first == second).then_some(values)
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

    /// Invoke the callback once after reserving all distinct indices.
    ///
    /// Exhaustion is rejected before the callback; generations never wrap.
    /// Callback panic or acquisition failure restores already reserved stamps
    /// without touching their payloads. Publication has no user/fallible work.
    pub fn transaction<const N: usize, R>(
        &self,
        keys: [usize; N],
        update: impl FnOnce([u32; N]) -> ([u32; N], R),
    ) -> Result<R, Error> {
        let ordered = order(keys, self.cells.len())?;
        let mut reservation = Reservation {
            cells: ordered.map(|(key, _)| &self.cells[key]),
            stamps: [0; N],
            held: 0,
        };
        let mut old = [0; N];
        let mut attempts = 0;
        for (position, &(_, input)) in ordered.iter().enumerate() {
            let cell = reservation.cells[position];
            loop {
                let stamp = cell.stamp.load(SeqCst);
                if stamp & LOCKED != 0 {
                    pause(&mut attempts);
                    continue;
                }
                if stamp == MAX_GENERATION {
                    return Err(Error::GenerationExhausted);
                }
                if cell
                    .stamp
                    .compare_exchange_weak(stamp, stamp | LOCKED, SeqCst, SeqCst)
                    .is_ok()
                {
                    reservation.stamps[position] = stamp;
                    reservation.held += 1;
                    old[input] = cell.value.load(SeqCst);
                    break;
                }
                pause(&mut attempts);
            }
        }

        let (new, result) = update(old);
        // Resolve indices and generation arithmetic before the first payload
        // store. Every reserved old generation is strictly below MAX_GENERATION.
        let publication: [(&Cell, u32, u64); N] = std::array::from_fn(|position| {
            (
                reservation.cells[position],
                new[ordered[position].1],
                reservation.stamps[position] + 1,
            )
        });

        // Only scalar SC stores and fixed-array iteration remain. All stamps
        // stay locked until every payload has been installed.
        for &(cell, value, _) in &publication {
            cell.value.store(value, SeqCst);
        }
        for &(cell, _, generation) in &publication {
            cell.stamp.store(generation, SeqCst);
        }
        reservation.held = 0;
        Ok(result)
    }

    pub fn storage_bytes(&self) -> usize {
        std::mem::size_of_val(&*self.cells)
    }
}

struct Reservation<'a, const N: usize> {
    cells: [&'a Cell; N],
    stamps: [u64; N],
    held: usize,
}

impl<const N: usize> Drop for Reservation<'_, N> {
    fn drop(&mut self) {
        for (cell, &stamp) in self.cells.iter().zip(&self.stamps).take(self.held) {
            cell.stamp.store(stamp, SeqCst);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::{Barrier, mpsc};

    #[test]
    fn callback_panic_restores_stamps_and_payloads() {
        let cells = SplitCells::new([3, 7]);
        let mut calls = 0;
        let failed = catch_unwind(AssertUnwindSafe(|| {
            cells.transaction([1, 0], |old| -> ([u32; 2], ()) {
                calls += 1;
                assert_eq!(old, [7, 3]);
                panic!("staged callback failure");
            })
        }));
        assert!(failed.is_err());
        assert_eq!(calls, 1);
        assert_eq!(cells.snapshot([0, 1]), [3, 7]);
        assert!(cells.cells.iter().all(|cell| cell.stamp.load(SeqCst) == 0));

        let old = cells.transaction([1, 0], |old| ([9, 5], old)).unwrap();
        assert_eq!(old, [7, 3]);
        assert_eq!(cells.snapshot([0, 1]), [5, 9]);
        assert_eq!(cells.read(0), 5);
        assert_eq!(cells.storage_bytes(), 2 * 64);
    }

    #[test]
    fn exhaustion_releases_partial_reservation_before_callback() {
        let cells = SplitCells::new([11, 17]);
        cells.cells[1].stamp.store(MAX_GENERATION, SeqCst);
        let mut calls = 0;
        assert_eq!(
            cells.transaction([0, 1], |_| {
                calls += 1;
                ([99, 99], ())
            }),
            Err(Error::GenerationExhausted)
        );
        assert_eq!(calls, 0);
        assert_eq!(cells.cells[0].stamp.load(SeqCst), 0);
        assert_eq!(cells.cells[1].stamp.load(SeqCst), MAX_GENERATION);
        assert_eq!(cells.snapshot([0, 1]), [11, 17]);

        // The final available generation is usable once, but must never wrap.
        cells.cells[1].stamp.store(MAX_GENERATION - 1, SeqCst);
        cells
            .transaction([0, 1], |[a, b]| ([a + 1, b + 1], ()))
            .unwrap();
        assert_eq!(cells.cells[1].stamp.load(SeqCst), MAX_GENERATION);
        assert_eq!(cells.snapshot([0, 1]), [12, 18]);
        assert_eq!(
            cells.transaction::<1, ()>([1], |_| panic!("exhausted callback ran")),
            Err(Error::GenerationExhausted)
        );
        assert_eq!(cells.read(1), 18);
    }

    #[test]
    fn in_flight_callback_excludes_its_footprint_only() {
        let cells = SplitCells::new([1, 2, 7]);
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            let writer_cells = &cells;
            let writer = scope.spawn(move || {
                writer_cells
                    .transaction([1, 0], |old| {
                        entered_tx.send(old).unwrap();
                        release_rx.recv().unwrap();
                        ([20, 10], ())
                    })
                    .unwrap();
            });
            let old = entered_rx.recv().unwrap();
            let reserved = cells.try_snapshot([0, 1]);
            let independent = cells.try_snapshot([2]);
            // Release the writer before assertions, so a failing assertion
            // cannot strand it while the scoped threads are being joined.
            release_tx.send(()).unwrap();
            writer.join().unwrap();
            assert_eq!(old, [2, 1]);
            assert_eq!(reserved, None);
            assert_eq!(independent, Some([7]));
        });
        assert_eq!(cells.snapshot([0, 1, 2]), [10, 20, 7]);
    }

    #[test]
    fn overlapping_writers_preserve_three_cell_snapshot_invariant() {
        const STEPS: u32 = 2_000;
        let cells = SplitCells::new([0, 0, 0]);
        let start = Barrier::new(4);
        std::thread::scope(|scope| {
            let left = scope.spawn(|| {
                start.wait();
                let mut calls = 0;
                for _ in 0..STEPS {
                    cells
                        .transaction([0, 1], |[a, b]| {
                            calls += 1;
                            ([a + 1, b + 1], ())
                        })
                        .unwrap();
                }
                calls
            });
            let right = scope.spawn(|| {
                start.wait();
                let mut calls = 0;
                for _ in 0..STEPS {
                    cells
                        .transaction([2, 1], |[c, b]| {
                            calls += 1;
                            ([c + 1, b + 1], ())
                        })
                        .unwrap();
                }
                calls
            });
            let reader = scope.spawn(|| {
                start.wait();
                for step in 0..STEPS {
                    let [a, b, c] = cells.snapshot([0, 1, 2]);
                    assert_eq!(b, a + c, "fractured overlapping transaction");
                    if step & 31 == 0 {
                        std::thread::yield_now();
                    }
                }
            });
            start.wait();
            assert_eq!(left.join().unwrap(), STEPS);
            assert_eq!(right.join().unwrap(), STEPS);
            reader.join().unwrap();
        });
        assert_eq!(cells.snapshot([0, 1, 2]), [STEPS, 2 * STEPS, STEPS]);
    }
}
