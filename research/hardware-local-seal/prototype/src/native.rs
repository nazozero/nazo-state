//! Paid compatibility bridge between scalar seals and native ownership.
//!
//! The registry lock protects handle-to-Arc acquisition and slot reuse. It
//! already gives the required group atomicity: adding a seal here is redundant
//! and is deliberately NOT advertised as a new native publication algorithm.
//! Returned Arcs keep objects alive after registry roots and handles change.

use crate::group;
use std::sync::{Arc, RwLock};

struct Registry<T> {
    slots: RwLock<Box<[Option<Arc<T>>]>>,
}

pub struct Writer<T, const K: usize> {
    registry: Arc<Registry<T>>,
    seals: group::Writer<K>,
    bank: usize,
}

pub struct Reader<T, const K: usize> {
    registry: Arc<Registry<T>>,
    seals: group::Reader<K>,
}

impl<T, const K: usize> Clone for Reader<T, K> {
    fn clone(&self) -> Self {
        Self {
            registry: Arc::clone(&self.registry),
            seals: self.seals.clone(),
        }
    }
}

/// Moves each T into its own stable allocation. No T: Clone requirement.
/// Two fixed banks allow slot reuse while old returned Arcs remain alive.
pub fn new<T, const K: usize>(initial: [T; K]) -> (Writer<T, K>, Reader<T, K>) {
    assert!(K > 0 && K <= 32_768);
    let mut slots: Box<[Option<Arc<T>>]> = (0..2 * K).map(|_| None).collect();
    for (slot, value) in slots[..K].iter_mut().zip(initial) {
        *slot = Some(Arc::new(value));
    }
    let (writer, reader) = group::new::<K, false>(std::array::from_fn(|i| i as u16));
    let registry = Arc::new(Registry {
        slots: RwLock::new(slots),
    });
    (
        Writer {
            registry: Arc::clone(&registry),
            seals: writer,
            bank: 0,
        },
        Reader {
            registry,
            seals: reader,
        },
    )
}

impl<T, const K: usize> Reader<T, K> {
    /// The lock must precede decoding. Cloning after unlocking would leave an
    /// acquisition gap in which the registry slot could be replaced/freed.
    pub fn read_all(&self) -> [Arc<T>; K] {
        let slots = self.registry.slots.read().expect("registry poisoned");
        let handles = self.seals.read_all();
        std::array::from_fn(|i| {
            Arc::clone(
                slots[usize::from(handles[i])]
                    .as_ref()
                    .expect("live handle"),
            )
        })
    }
}

impl<T, const K: usize> Writer<T, K> {
    /// User code and allocations finish before the first physical installation.
    /// The API has one writer capability, as does the underlying scalar type.
    pub fn prepare_and_replace<F>(&mut self, prepare: F) -> Result<group::WriteCost, group::Error>
    where
        F: FnOnce() -> [T; K],
    {
        self.replace(prepare())
    }

    /// Returned costs count only seal accesses. Each call additionally incurs
    /// K Arc allocations, one registry write-lock acquisition, registry writes
    /// and removal of K old roots; eventual T destruction is also charged.
    ///
    /// A panicking destructor runs after publication and outside the lock.
    /// That panic cannot imply rollback; the new group is already committed.
    pub fn replace(&mut self, next: [T; K]) -> Result<group::WriteCost, group::Error> {
        let staged = next.map(Arc::new);
        let next_bank = 1 - self.bank;
        let next_start = next_bank * K;
        let old_start = self.bank * K;
        let handles = std::array::from_fn(|i| (next_start + i) as u16);
        let mut slots = self.registry.slots.write().expect("registry poisoned");
        // This check precedes Repair creation: dropping a prepared Repair can
        // commit, so no panic-capable invariant check belongs after that point.
        assert!(
            slots[next_start..next_start + K]
                .iter()
                .all(Option::is_none)
        );
        // Generation/admission errors occur before any registry mutation.
        let mut repair = self.seals.begin_group(handles)?;
        for (slot, value) in slots[next_start..next_start + K].iter_mut().zip(staged) {
            *slot = Some(value);
        }
        while repair.step().is_some() {}
        let cost = repair.cost();
        drop(repair);
        // Only move old Arcs here. Arbitrary T::drop must run outside the lock.
        let retired: [Option<Arc<T>>; K] = std::array::from_fn(|i| slots[old_start + i].take());
        self.bank = next_bank;
        drop(slots);
        drop(retired);
        Ok(cost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Tracked {
        id: usize,
        payload: Box<[u8]>,
        drops: Arc<AtomicUsize>,
    }

    impl Drop for Tracked {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn values<const K: usize>(version: usize, drops: &Arc<AtomicUsize>) -> [Tracked; K] {
        std::array::from_fn(|i| Tracked {
            id: version * K + i,
            payload: vec![version as u8; 1024].into_boxed_slice(),
            drops: Arc::clone(drops),
        })
    }

    #[test]
    fn nonclone_values_move_and_borrows_survive_slot_reuse() {
        let drops = Arc::new(AtomicUsize::new(0));
        let initial = values::<3>(0, &drops);
        let original_payload = initial[0].payload.as_ptr();
        let (mut writer, reader) = new(initial);
        let held = reader.read_all();
        assert_eq!(held[0].payload.as_ptr(), original_payload);
        let borrowed: &Tracked = &held[0];
        let object_address = std::ptr::from_ref(borrowed);
        for version in 1..=100 {
            writer.replace(values(version, &drops)).unwrap();
            assert_eq!(borrowed.id, 0);
            assert_eq!(std::ptr::from_ref(borrowed), object_address);
        }
        let latest = reader.read_all();
        assert_eq!(latest[0].id, 300);
        // There are 101 versions, only initial and current remain live.
        assert_eq!(drops.load(Ordering::SeqCst), 99 * 3);
        drop(held);
        assert_eq!(drops.load(Ordering::SeqCst), 100 * 3);
        drop(latest);
        drop(writer);
        drop(reader);
        assert_eq!(drops.load(Ordering::SeqCst), 101 * 3);
    }

    #[test]
    fn reader_paused_after_acquisition_does_not_block_publication() {
        let drops = Arc::new(AtomicUsize::new(0));
        let (mut writer, reader) = new(values::<2>(0, &drops));
        let acquired = Barrier::new(2);
        let resume = Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let held = reader.read_all();
                acquired.wait();
                resume.wait();
                assert_eq!([held[0].id, held[1].id], [0, 1]);
                assert!(held[0].payload.iter().all(|&b| b == 0));
            });
            acquired.wait();
            for version in 1..=256 {
                writer.replace(values(version, &drops)).unwrap();
            }
            assert_eq!(reader.read_all()[0].id, 512);
            assert_eq!(drops.load(Ordering::SeqCst), 255 * 2);
            resume.wait();
        });
        assert_eq!(drops.load(Ordering::SeqCst), 256 * 2);
    }

    #[test]
    fn preparation_panic_preserves_state_and_writer_admission() {
        let (mut writer, reader) = new([Box::new(11), Box::new(12)]);
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = writer.prepare_and_replace(|| panic!("before publication"));
        }));
        assert!(panic.is_err());
        assert_eq!(**reader.read_all()[0], 11);
        writer.replace([Box::new(21), Box::new(22)]).unwrap();
        assert_eq!(**reader.read_all()[1], 22);
    }

    struct DropPanic {
        id: usize,
        panic: bool,
    }

    impl Drop for DropPanic {
        fn drop(&mut self) {
            assert!(!self.panic, "postcommit destructor panic");
        }
    }

    #[test]
    fn destructor_panic_is_postcommit_and_does_not_poison_registry() {
        let (mut writer, reader) = new([DropPanic { id: 0, panic: true }]);
        let result = catch_unwind(AssertUnwindSafe(|| {
            let _ = writer.replace([DropPanic {
                id: 1,
                panic: false,
            }]);
        }));
        assert!(result.is_err());
        assert_eq!(reader.read_all()[0].id, 1);
        writer
            .replace([DropPanic {
                id: 2,
                panic: false,
            }])
            .unwrap();
        assert_eq!(reader.read_all()[0].id, 2);
    }
}
